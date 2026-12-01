//! The local Kubernetes cluster: a switch and a node count, like Docker Desktop's. Its state is that of its containers.
use crate::{
    parse::{Container, State},
    state::{Cmd, Data, Kind, Task},
    theme,
};
use eframe::egui::{self, RichText, Ui};

/// The first node's container (`docker kubernetes enable` creates it); workers add `-2`, `-3`, ...
pub const CONTAINER: &str = "sasta-kubernetes";

#[derive(Default)]
pub struct UiState {
    /// Nodes to enable; 0 = follow the cluster.
    pub nodes: u32,
    /// The app looked once, at startup, whether the cluster has to be started again.
    pub checked: bool,
}

pub fn cluster(data: &Data) -> Option<&Container> {
    data.containers.iter().find(|c| c.name == CONTAINER)
}

pub fn nodes(data: &Data) -> Vec<&Container> {
    let mut v: Vec<&Container> = data
        .containers
        .iter()
        .filter(|c| c.name.strip_prefix(CONTAINER).is_some_and(|r| r.is_empty() || r.strip_prefix('-').is_some_and(|n| n.parse::<u32>().is_ok())))
        .collect();
    v.sort_by_key(|c| (c.name.len(), c.name.clone()));
    v
}

fn enable(label: &str, nodes: u32) -> Cmd {
    Cmd::Task(Task::new(label, &["kubernetes", "enable", "--nodes", &nodes.to_string()]))
}

pub fn show(ui: &mut Ui, data: &Data, st: &mut UiState, out: &mut Vec<Cmd>) {
    ui.heading("Kubernetes");
    ui.label("A real cluster (k3s) on this computer. Enabling it adds the kubectl context “sasta-docker”. LoadBalancer and NodePort services answer on localhost.");
    ui.separator();
    if !data.is_loaded(Kind::Containers) {
        ui.label(RichText::new("Loading…").weak());
        return;
    }
    let found = cluster(data);
    let members = nodes(data);
    let running = found.is_some_and(|c| c.state == State::Running);
    let have = members.len() as u32;
    let mut want = if st.nodes == 0 { have.max(1) } else { st.nodes };
    theme::card(ui, |ui| {
        ui.horizontal(|ui| {
            let (text, color) = match (found, running) {
                (_, true) => ("running", theme::GREEN),
                (Some(_), false) => ("stopped", theme::AMBER),
                (None, _) => ("disabled", theme::GREY),
            };
            theme::pill(ui, text, color);
            ui.label("Nodes");
            if ui.add(egui::DragValue::new(&mut want).range(1..=10)).on_hover_text("Each extra node costs a few hundred MB of RAM").changed() {
                st.nodes = want;
            }
            if !running && theme::primary_button(ui, "▶ Enable") {
                // without a choice, the cluster comes back with the nodes it had
                if st.nodes == 0 {
                    out.push(Cmd::Task(Task::new("Enable Kubernetes (the first time downloads about 85 MB)", &["kubernetes", "enable"])));
                } else {
                    out.push(enable("Enable Kubernetes", want));
                }
            }
            if running && want != have && theme::primary_button(ui, "Apply node count") {
                out.push(enable(&format!("Resize Kubernetes to {want} nodes"), want));
            }
            if found.is_some() && ui.button("■ Disable").on_hover_text("Stop the cluster; its data is kept").clicked() {
                out.push(Cmd::Task(Task::new("Disable Kubernetes", &["kubernetes", "disable"])));
            }
            if theme::danger_button(ui, "Reset") {
                out.push(Cmd::Confirm("Delete the Kubernetes cluster and everything in it?".into(), Task::new("Reset Kubernetes", &["kubernetes", "reset"])));
            }
        });
    });
    for c in &members {
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                let up = c.state == State::Running;
                theme::pill(ui, if up { "up" } else { "down" }, if up { theme::GREEN } else { theme::AMBER });
                ui.label(RichText::new(&c.name).strong());
                ui.label(RichText::new(if c.name == CONTAINER { "control plane + worker" } else { "worker" }).weak());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(up, egui::Button::new("📈 Usage")).clicked() {
                        out.push(Cmd::Stats { id: c.id.clone(), name: c.name.clone() });
                    }
                    if ui.button("📜 Logs").clicked() {
                        out.push(Cmd::Logs { id: c.id.clone(), name: c.name.clone() });
                    }
                });
            });
        });
    }
    if running {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for (label, what) in [("🖧 Node status", "nodes"), ("📦 Pods", "pods"), ("🌐 Services", "services")] {
                if ui.button(label).clicked() {
                    let all: &[&str] = if what == "nodes" { &["-o", "wide"] } else { &["-A", "-o", "wide"] };
                    out.push(Cmd::Console(label.into(), [&["kubectl", "get", what], all].concat().iter().map(|s| s.to_string()).collect()));
                }
            }
            if ui.button("📋 Copy kubectl command").clicked() {
                out.push(Cmd::Copy("kubectl --context sasta-docker get pods -A".into()));
            }
        });
        ui.add_space(6.0);
        ui.label(RichText::new("To run an image you built here, load it first: docker kubernetes load <image>").weak());
    }
}
