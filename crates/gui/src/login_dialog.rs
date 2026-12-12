//! "Registry login" window: log in to Docker Hub or any other registry, see where you are logged in, log out.
use crate::{
    theme,
    worker::{self, Res, background},
};
use eframe::egui::{self, RichText};
use std::sync::mpsc::Receiver;

/// How the engine names Docker Hub.
const HUB: &str = "registry-1.docker.io";
const SERVERS: [(&str, &str); 4] = [("Docker Hub", ""), ("GitHub (ghcr.io)", "ghcr.io"), ("GitLab", "registry.gitlab.com"), ("Quay", "quay.io")];

pub struct LoginDialog {
    server: String,
    user: String,
    token: String,
    /// registry, user
    logins: Vec<(String, String)>,
    listing: Option<Receiver<Res<String>>>,
    /// a running login or logout, with the message for when it worked
    working: Option<(Receiver<Res<()>>, String)>,
    note: Option<Res<String>>,
}

fn title(registry: &str) -> &str {
    if registry == HUB || registry.is_empty() { "Docker Hub" } else { registry }
}

/// `registry<TAB>user` lines of `docker login --list`.
fn parse_logins(out: &str) -> Vec<(String, String)> {
    out.lines().filter_map(|l| l.trim_end().split_once('\t')).map(|(r, u)| (r.to_string(), u.to_string())).collect()
}

impl LoginDialog {
    pub fn open(ctx: &egui::Context) -> Self {
        let mut d = LoginDialog { server: String::new(), user: String::new(), token: String::new(), logins: vec![], listing: None, working: None, note: None };
        d.reload(ctx);
        d
    }

    fn reload(&mut self, ctx: &egui::Context) {
        self.listing = Some(background(ctx, || worker::run_cli(&worker::args(&["login", "--list"]))));
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(r) = self.listing.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.listing = None;
            match r {
                Ok(o) => self.logins = parse_logins(&o),
                Err(e) => self.note = Some(Err(e)),
            }
        }
        if let Some(r) = self.working.as_ref().and_then(|(rx, _)| rx.try_recv().ok()) {
            let done = self.working.take().map(|(_, m)| m).unwrap_or_default();
            self.note = Some(r.map(|()| done));
            self.reload(ctx);
        }
    }

    fn login(&mut self, ctx: &egui::Context) {
        let (server, user) = (self.server.trim().to_string(), self.user.trim().to_string());
        let mut a = worker::args(&["login", "-u", &user, "--password-stdin"]);
        a.extend((!server.is_empty()).then(|| server.clone()));
        // a pasted token often brings a space or a line break along
        let token = std::mem::take(&mut self.token).trim().to_string();
        self.note = None;
        self.working = Some((background(ctx, move || worker::run_cli_input(&a, &token)), format!("Logged in to {} as {user}", title(&server))));
    }

    fn logout(&mut self, ctx: &egui::Context, registry: String) {
        self.note = None;
        let done = format!("Logged out of {}", title(&registry));
        self.working = Some((background(ctx, move || worker::run_cli(&worker::args(&["logout", &registry])).map(drop)), done));
    }
}

/// False once the window is closed.
pub fn show(ctx: &egui::Context, d: &mut LoginDialog) -> bool {
    let (mut open, mut close) = (true, false);
    d.poll(ctx);
    egui::Window::new("Registry login").open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).order(egui::Order::Foreground).show(ctx, |ui| {
        ui.set_width(440.0);
        let idle = d.working.is_none();
        let mut leave = None;
        for (reg, user) in &d.logins {
            ui.horizontal(|ui| {
                ui.label(RichText::new(title(reg)).strong());
                ui.label(format!("logged in as {user}"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(idle, egui::Button::new("Log out")).clicked() {
                        leave = Some(reg.clone());
                    }
                });
            });
        }
        if let Some(reg) = leave {
            d.logout(ctx, reg);
        }
        if d.logins.is_empty() && d.listing.is_none() {
            ui.label(RichText::new("Not logged in anywhere. Public images do not need a login.").weak());
        }
        ui.separator();
        ui.horizontal(|ui| {
            for (name, server) in SERVERS {
                if ui.selectable_label(d.server.trim() == server, name).clicked() {
                    d.server = server.into();
                }
            }
        });
        let mut enter = false;
        egui::Grid::new("login").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            for (label, value, hint, secret) in [
                ("Registry", &mut d.server, "empty = Docker Hub, or e.g. localhost:5000", false),
                ("Username", &mut d.user, "your account name", false),
                ("Password", &mut d.token, "password or access token", true),
            ] {
                let l = ui.label(label);
                let r = ui.add(egui::TextEdit::singleline(value).password(secret).hint_text(hint).desired_width(330.0)).labelled_by(l.id);
                enter |= secret && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.end_row();
            }
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("An access token is safer than your password:").weak().small());
            let url = match d.server.trim() {
                "" => Some("https://app.docker.com/settings/personal-access-tokens"),
                "ghcr.io" => Some("https://github.com/settings/tokens"),
                "registry.gitlab.com" => Some("https://gitlab.com/-/user_settings/personal_access_tokens"),
                _ => None,
            };
            match url {
                Some(u) => drop(ui.hyperlink_to(RichText::new("create one").small(), u)),
                None => drop(ui.label(RichText::new("create one on the registry's site").weak().small())),
            }
        });
        match &d.note {
            Some(Ok(m)) => drop(ui.colored_label(theme::GREEN, m)),
            Some(Err(m)) => drop(ui.colored_label(theme::RED, m)),
            None => {}
        }
        ui.horizontal(|ui| {
            let ready = idle && !d.user.trim().is_empty() && !d.token.trim().is_empty();
            let go = ui.add_enabled(ready, egui::Button::new(RichText::new("Log in").color(egui::Color32::WHITE)).fill(theme::ACCENT)).clicked();
            if go || (enter && ready) {
                d.login(ctx);
            }
            close = ui.button("Close").clicked();
            if !idle || d.listing.is_some() {
                ui.spinner();
            }
        });
    });
    open && !close
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_login_list() {
        let l = parse_logins("ghcr.io\tme\r\nregistry-1.docker.io\tyou\n\n");
        assert_eq!(l, [("ghcr.io".to_string(), "me".to_string()), (HUB.to_string(), "you".to_string())]);
        assert_eq!((title(&l[0].0), title(&l[1].0), title("")), ("ghcr.io", "Docker Hub", "Docker Hub"));
    }
}
