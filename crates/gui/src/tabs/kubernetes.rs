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
    /// Ticked add-ons; None = follow the cluster.
    pub ingress: Option<bool>,
    pub metrics: Option<bool>,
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

/// `kubernetes enable` with what was chosen; anything left alone comes back as it was.
fn enable(label: &str, nodes: Option<u32>, ingress: Option<bool>, metrics: Option<bool>) -> Cmd {
    let mut a: Vec<String> = vec!["kubernetes".into(), "enable".into()];
    if let Some(n) = nodes {
        a.extend(["--nodes".into(), n.to_string()]);
    }
    for (name, on) in [("ingress", ingress), ("metrics", metrics)] {
        if let Some(on) = on {
            a.push(if on { format!("--{name}") } else { format!("--no-{name}") });
        }
    }
    Cmd::Task(Task { label: label.into(), steps: vec![a] })
}

/// `docker kubernetes` remembers an add-on as a volume of this name.
fn remembered(data: &Data, addon: &str) -> bool {
    data.volumes.iter().any(|v| v.name == format!("sasta-k8s-opt-{addon}"))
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
            let mut ingress = st.ingress.unwrap_or_else(|| remembered(data, "ingress-nginx") || remembered(data, "ingress-traefik"));
            let mut metrics = st.metrics.unwrap_or_else(|| !remembered(data, "no-metrics"));
            ui.add_enabled_ui(!running, |ui| {
                if ui.checkbox(&mut ingress, "Ingress").on_hover_text("ingress-nginx on localhost:80 and :443. Costs extra memory. Disable the cluster to change it").changed() {
                    st.ingress = Some(ingress);
                }
                if ui.checkbox(&mut metrics, "Metrics").on_hover_text("metrics-server, for kubectl top. Disable the cluster to change it").changed() {
                    st.metrics = Some(metrics);
                }
            });
            if !running && theme::primary_button(ui, "▶ Enable") {
                // without a choice, the cluster comes back as it was
                let nodes = (st.nodes != 0).then_some(want);
                out.push(enable("Enable Kubernetes (the first time downloads about 85 MB)", nodes, st.ingress, st.metrics));
            }
            if running && want != have && theme::primary_button(ui, "Apply node count") {
                out.push(enable(&format!("Resize Kubernetes to {want} nodes"), Some(want), None, None));
            }
            if found.is_some() && ui.button("■ Disable").on_hover_text("Stop the cluster; its data is kept").clicked() {
                out.push(Cmd::Task(Task::new("Disable Kubernetes", &["kubernetes", "disable"])));
            }
            if theme::danger_button(ui, "Reset") {
                // what was ticked belongs to the cluster that is about to be deleted
                (st.nodes, st.ingress, st.metrics) = (0, None, None);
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
        ui.label(RichText::new("A pod that asks for an image you built here gets it by itself (do not use imagePullPolicy: Always).").weak());
    }
}
