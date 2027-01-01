//! Standalone per-core CPU / chiplet temperature dialog (PR 1 scope).
//! Follows the Plan A visual style (Tiles | Bars segmented toggle, grouped
//! P/E/LP-E/Chiplet headers, thermal level color bars, neutral min–max & ΔT)
//! while deferring Peak tracking, per-core limits, ΔT alerts, and the settings
//! popover to follow-up work.

use gtk::glib;
use gtk::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::AdwWindowExt;
use omen_types::{CoreKind, CoreTemp};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::i18n;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Tiles,
    Bars,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TempLevel {
    Cool,
    Ok,
    Warm,
    Hot,
    Crit,
}

fn temp_level(t: i32) -> TempLevel {
    if t >= 85 {
        TempLevel::Crit
    } else if t >= 75 {
        TempLevel::Hot
    } else if t >= 60 {
        TempLevel::Warm
    } else if t >= 42 {
        TempLevel::Ok
    } else {
        TempLevel::Cool
    }
}

fn temp_text_class(level: TempLevel) -> &'static str {
    match level {
        TempLevel::Cool => "os-t-cool",
        TempLevel::Ok => "os-t-ok",
        TempLevel::Warm => "os-t-warm",
        TempLevel::Hot => "os-t-hot",
        TempLevel::Crit => "os-t-crit",
    }
}

fn bar_level_class(level: TempLevel) -> &'static str {
    match level {
        TempLevel::Cool => "os-f-cool",
        TempLevel::Ok => "os-f-ok",
        TempLevel::Warm => "os-f-warm",
        TempLevel::Hot => "os-f-hot",
        TempLevel::Crit => "os-f-crit",
    }
}

fn short_label(label: &str) -> String {
    label.replace("Core ", "C")
}

fn group_title(kind: CoreKind) -> &'static str {
    match kind {
        CoreKind::Performance => i18n::t("mon_core_group_p"),
        CoreKind::Efficiency => i18n::t("mon_core_group_e"),
        CoreKind::LowPower => i18n::t("mon_core_group_lpe"),
        CoreKind::Chiplet => i18n::t("mon_core_group_chiplet"),
        CoreKind::Core => i18n::t("mon_core_group_core"),
    }
}

fn kind_order(kind: CoreKind) -> u8 {
    match kind {
        CoreKind::Performance => 0,
        CoreKind::Efficiency => 1,
        CoreKind::LowPower => 2,
        CoreKind::Core => 3,
        CoreKind::Chiplet => 4,
    }
}

fn range_summary(cores: &[CoreTemp]) -> Option<String> {
    let mut min_t: Option<i32> = None;
    let mut max_core: Option<(&str, i32)> = None;
    for c in cores {
        let Some(t) = c.temp_c else { continue };
        min_t = Some(min_t.map_or(t, |m| m.min(t)));
        if max_core.is_none_or(|(_, best)| t > best) {
            max_core = Some((&c.label, t));
        }
    }
    let (hot_label, max_t) = max_core?;
    let min_v = min_t.unwrap_or(max_t);
    let spread = max_t - min_v;
    Some(format!("{min_v}–{max_t}°C · {hot_label} · Δ{spread}°C"))
}

fn group_range_text(cores: &[CoreTemp], kind: CoreKind) -> String {
    let mut min_t: Option<i32> = None;
    let mut max_t: Option<i32> = None;
    for c in cores {
        if c.kind != kind {
            continue;
        }
        let Some(t) = c.temp_c else { continue };
        min_t = Some(min_t.map_or(t, |m| m.min(t)));
        max_t = Some(max_t.map_or(t, |m| m.max(t)));
    }
    match (min_t, max_t) {
        (Some(lo), Some(hi)) => format!("{lo}–{hi}°C · Δ{}°C", hi - lo),
        _ => "──".to_string(),
    }
}

struct CoreWidget {
    temp_label: gtk::Label,
    bar: gtk::ProgressBar,
}

struct ModalRenderState {
    signature: Vec<(String, CoreKind)>,
    rendered_mode: ViewMode,
    widgets: Vec<CoreWidget>,
    group_hints: Vec<(CoreKind, gtk::Label)>,
}

pub(super) struct CoreTempsController {
    pub button: gtk::Button,
    window: adw::Window,
    subtitle: gtk::Label,
    body: gtk::Box,
    view_mode: Cell<ViewMode>,
    latest: RefCell<Vec<CoreTemp>>,
    render_state: RefCell<ModalRenderState>,
}

pub(super) fn build_core_temps_controller() -> Rc<CoreTempsController> {
    let button = gtk::Button::builder()
        .label(i18n::t("mon_core_temps_btn"))
        .css_classes(["os-core-open-btn"])
        .valign(gtk::Align::Center)
        .tooltip_text(i18n::t("mon_core_temps_title"))
        .visible(false)
        .build();

    let window = adw::Window::builder()
        .title(i18n::t("mon_core_temps_title"))
        .default_width(680)
        .default_height(460)
        .modal(true)
        .hide_on_close(true)
        .css_classes(["os-core-modal"])
        .build();

    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();

    let header_bar = adw::HeaderBar::new();
    root.append(&header_bar);

    // Top modal toolbar: title + neutral min–max/hottest/ΔT subtitle + Tiles | Bars toggle
    let toolbar = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(12)
        .margin_start(18)
        .margin_end(18)
        .margin_top(12)
        .margin_bottom(10)
        .build();

    let title_col = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .hexpand(true)
        .build();
    title_col.append(
        &gtk::Label::builder()
            .label(i18n::t("mon_core_temps_title"))
            .css_classes(["os-panel-title"])
            .halign(gtk::Align::Start)
            .build(),
    );
    let subtitle = gtk::Label::builder()
        .label("──")
        .css_classes(["os-core-spread"])
        .halign(gtk::Align::Start)
        .build();
    title_col.append(&subtitle);
    toolbar.append(&title_col);

    let mode_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .css_classes(["linked"])
        .valign(gtk::Align::Center)
        .build();
    let tiles_btn = gtk::ToggleButton::builder()
        .label(i18n::t("mon_core_view_tiles"))
        .active(true)
        .build();
    let bars_btn = gtk::ToggleButton::builder()
        .label(i18n::t("mon_core_view_bars"))
        .group(&tiles_btn)
        .build();
    mode_box.append(&tiles_btn);
    mode_box.append(&bars_btn);
    toolbar.append(&mode_box);

    root.append(&toolbar);
    root.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    let body = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(14)
        .margin_start(18)
        .margin_end(18)
        .margin_top(14)
        .margin_bottom(18)
        .build();

    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .vexpand(true)
        .child(&body)
        .build();
    root.append(&scroll);

    window.set_content(Some(&root));

    let controller = Rc::new(CoreTempsController {
        button,
        window,
        subtitle,
        body,
        view_mode: Cell::new(ViewMode::Tiles),
        latest: RefCell::new(Vec::new()),
        render_state: RefCell::new(ModalRenderState {
            signature: Vec::new(),
            rendered_mode: ViewMode::Tiles,
            widgets: Vec::new(),
            group_hints: Vec::new(),
        }),
    });

    // Close modal on Escape
    let key_ctrl = gtk::EventControllerKey::new();
    let weak_win = controller.window.downgrade();
    key_ctrl.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            if let Some(win) = weak_win.upgrade() {
                win.close();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    controller.window.add_controller(key_ctrl);

    // Open modal centered over the main window
    let weak_ctrl = Rc::downgrade(&controller);
    controller.button.connect_clicked(move |btn| {
        if let Some(ctrl) = weak_ctrl.upgrade() {
            if let Some(parent) = btn.root().and_downcast::<gtk::Window>() {
                ctrl.window.set_transient_for(Some(&parent));
            }
            ctrl.refresh_modal();
            ctrl.window.present();
        }
    });

    // Tiles | Bars toggle handlers
    let weak_ctrl = Rc::downgrade(&controller);
    tiles_btn.connect_toggled(move |btn| {
        if btn.is_active() {
            if let Some(ctrl) = weak_ctrl.upgrade() {
                ctrl.view_mode.set(ViewMode::Tiles);
                ctrl.refresh_modal();
            }
        }
    });
    let weak_ctrl = Rc::downgrade(&controller);
    bars_btn.connect_toggled(move |btn| {
        if btn.is_active() {
            if let Some(ctrl) = weak_ctrl.upgrade() {
                ctrl.view_mode.set(ViewMode::Bars);
                ctrl.refresh_modal();
            }
        }
    });

    controller
}

impl CoreTempsController {
    pub(super) fn update(&self, cores: &[CoreTemp]) {
        let has_data = !cores.is_empty();
        self.button.set_visible(has_data);
        *self.latest.borrow_mut() = cores.to_vec();
        if !has_data {
            if self.window.is_visible() {
                self.window.close();
            }
            return;
        }
        if self.window.is_visible() {
            self.refresh_modal();
        }
    }

    fn refresh_modal(&self) {
        let cores = self.latest.borrow();
        if cores.is_empty() {
            return;
        }

        match range_summary(&cores) {
            Some(text) => self.subtitle.set_label(&text),
            None => self.subtitle.set_label("──"),
        }

        let mode = self.view_mode.get();
        let new_sig: Vec<(String, CoreKind)> =
            cores.iter().map(|c| (c.label.clone(), c.kind)).collect();
        let mut state = self.render_state.borrow_mut();

        if state.signature != new_sig || state.rendered_mode != mode {
            while let Some(child) = self.body.first_child() {
                self.body.remove(&child);
            }
            state.widgets.clear();
            state.group_hints.clear();

            let mut present_kinds: Vec<CoreKind> = Vec::new();
            for c in cores.iter() {
                if !present_kinds.contains(&c.kind) {
                    present_kinds.push(c.kind);
                }
            }
            present_kinds.sort_by_key(|k| kind_order(*k));

            let mut slots: Vec<Option<CoreWidget>> = (0..cores.len()).map(|_| None).collect();

            for kind in present_kinds {
                let group_box = gtk::Box::builder()
                    .orientation(gtk::Orientation::Vertical)
                    .spacing(6)
                    .build();

                let group_head = gtk::Box::builder()
                    .orientation(gtk::Orientation::Horizontal)
                    .spacing(8)
                    .build();
                group_head.append(
                    &gtk::Label::builder()
                        .label(group_title(kind))
                        .css_classes(["os-core-group-title"])
                        .halign(gtk::Align::Start)
                        .hexpand(true)
                        .build(),
                );
                let hint = gtk::Label::builder()
                    .label("──")
                    .css_classes(["os-core-group-hint"])
                    .halign(gtk::Align::End)
                    .build();
                group_head.append(&hint);
                group_box.append(&group_head);
                state.group_hints.push((kind, hint));

                match mode {
                    ViewMode::Tiles => {
                        let flow = gtk::FlowBox::builder()
                            .selection_mode(gtk::SelectionMode::None)
                            .homogeneous(true)
                            .row_spacing(8)
                            .column_spacing(8)
                            .min_children_per_line(2)
                            .max_children_per_line(6)
                            .build();

                        for (idx, core) in cores.iter().enumerate() {
                            if core.kind != kind {
                                continue;
                            }
                            let tile = gtk::Box::builder()
                                .orientation(gtk::Orientation::Vertical)
                                .spacing(5)
                                .css_classes(["os-c-tile"])
                                .hexpand(true)
                                .build();
                            let name = gtk::Label::builder()
                                .label(short_label(&core.label))
                                .css_classes(["os-c-tile-top"])
                                .halign(gtk::Align::Start)
                                .build();
                            let temp_label = gtk::Label::builder()
                                .label("──")
                                .css_classes(["os-c-tile-val"])
                                .halign(gtk::Align::Start)
                                .build();
                            let bar = gtk::ProgressBar::builder()
                                .css_classes(["os-c-tile-bar"])
                                .hexpand(true)
                                .build();
                            tile.append(&name);
                            tile.append(&temp_label);
                            tile.append(&bar);
                            flow.insert(&tile, -1);

                            slots[idx] = Some(CoreWidget { temp_label, bar });
                        }
                        group_box.append(&flow);
                    }
                    ViewMode::Bars => {
                        let grid = gtk::Grid::builder()
                            .column_homogeneous(true)
                            .column_spacing(10)
                            .row_spacing(7)
                            .build();
                        let mut pos = 0i32;
                        for (idx, core) in cores.iter().enumerate() {
                            if core.kind != kind {
                                continue;
                            }
                            let row = gtk::Box::builder()
                                .orientation(gtk::Orientation::Horizontal)
                                .spacing(10)
                                .css_classes(["os-cd-row"])
                                .hexpand(true)
                                .build();
                            let name = gtk::Label::builder()
                                .label(short_label(&core.label))
                                .css_classes(["os-c-tile-top"])
                                .width_chars(5)
                                .xalign(0.0)
                                .build();
                            let bar = gtk::ProgressBar::builder()
                                .css_classes(["os-c-tile-bar"])
                                .hexpand(true)
                                .valign(gtk::Align::Center)
                                .build();
                            let temp_label = gtk::Label::builder()
                                .label("──")
                                .css_classes(["os-cd-temp"])
                                .width_chars(5)
                                .xalign(1.0)
                                .build();
                            row.append(&name);
                            row.append(&bar);
                            row.append(&temp_label);
                            grid.attach(&row, pos % 2, pos / 2, 1, 1);
                            pos += 1;

                            slots[idx] = Some(CoreWidget { temp_label, bar });
                        }
                        group_box.append(&grid);
                    }
                }

                self.body.append(&group_box);
            }

            state.widgets = slots.into_iter().flatten().collect();
            state.signature = new_sig;
            state.rendered_mode = mode;
        }

        for (kind, hint) in &state.group_hints {
            hint.set_label(&group_range_text(&cores, *kind));
        }

        for (widget, core) in state.widgets.iter().zip(cores.iter()) {
            for cls in ["os-t-cool", "os-t-ok", "os-t-warm", "os-t-hot", "os-t-crit"] {
                widget.temp_label.remove_css_class(cls);
            }
            for cls in ["os-f-cool", "os-f-ok", "os-f-warm", "os-f-hot", "os-f-crit"] {
                widget.bar.remove_css_class(cls);
            }
            match core.temp_c {
                Some(t) => {
                    let level = temp_level(t);
                    widget.temp_label.set_label(&format!("{t}°C"));
                    widget.temp_label.add_css_class(temp_text_class(level));
                    widget.bar.set_fraction((t.clamp(0, 100) as f64) / 100.0);
                    widget.bar.add_css_class(bar_level_class(level));
                }
                None => {
                    widget.temp_label.set_label("──");
                    widget.bar.set_fraction(0.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_level_matches_preview_thresholds() {
        assert_eq!(temp_level(41), TempLevel::Cool);
        assert_eq!(temp_level(42), TempLevel::Ok);
        assert_eq!(temp_level(60), TempLevel::Warm);
        assert_eq!(temp_level(75), TempLevel::Hot);
        assert_eq!(temp_level(85), TempLevel::Crit);
    }

    #[test]
    fn range_summary_and_short_label() {
        let cores = vec![
            CoreTemp {
                label: "Core 0".into(),
                kind: CoreKind::Core,
                temp_c: Some(47),
            },
            CoreTemp {
                label: "Core 3".into(),
                kind: CoreKind::Core,
                temp_c: Some(64),
            },
            CoreTemp {
                label: "Core 4".into(),
                kind: CoreKind::Core,
                temp_c: None,
            },
        ];
        assert_eq!(short_label("Core 3"), "C3");
        assert_eq!(short_label("Tccd1"), "Tccd1");
        assert_eq!(
            range_summary(&cores),
            Some("47–64°C · Core 3 · Δ17°C".into())
        );
        assert_eq!(group_range_text(&cores, CoreKind::Core), "47–64°C · Δ17°C");
    }
}
