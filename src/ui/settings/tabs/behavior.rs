//! Behavior tab: trigger and timings, look, and how the app / side-button pies are chosen.
//!
//! One column of titled panels (`widgets::panel`), the way the pages of a large application's
//! settings are laid out: what you press, how the pie looks, which pie opens for which app, then
//! startup and memory.

use crate::config::{
    AppGesture, AppIconStyle, Appearance, Config, DesktopMode, HudPosition, IconShadow, KeyPieMode,
    PieStyle, SideTarget, TargetApp, TouchClickAction,
};
use crate::geometry::{
    PIE_SIDES_RANGE, PIE_TURN_MAX, TRAIL_FAN_RANGE, TRAIL_GLIDE_RANGE, TRAIL_NODE_RANGE,
    TRAIL_REACH_RANGE, TRAIL_SHRINK_RANGE,
};
use crate::keys::Shortcut;
use crate::platform::Os;
use crate::ui::app::App;
use crate::ui::draw::rgb;
use crate::ui::pie::Material;
use crate::ui::settings::demo;
use crate::ui::settings::state::{BehaviorPage, Ed, Slot};
use crate::ui::settings::theme::*;
use crate::ui::settings::theme_picker::{theme_files, theme_picker};
use crate::ui::settings::widgets::*;
use crate::ui::symbols;
use eframe::egui::{self, Color32, Vec2};

/// How to put the extension in the browser: the files are written by the button above. A browser
/// only takes an extension that is signed by its store or that the person loads by hand.
const BRIDGE_INSTALL_HELP: &str = "Press the button of your browser: it opens the store page or the extensions page of that browser for you, with the files already written. Add the extension once and it connects within a minute. An extension from a store is updated by the store; one loaded from the folder is kept up to date by CursorPie.";

/// The line under the switch: which browsers are connected, or what is still missing.
fn bridge_status_text(st: &crate::bridge::Status) -> String {
    if !st.running {
        return "Not started yet: save the settings to start the link.".into();
    }
    if !st.browsers.is_empty() {
        let list: Vec<String> = st
            .browsers
            .iter()
            .map(|(b, n)| format!("{b} ({n} {})", if *n == 1 { "tab" } else { "tabs" }))
            .collect();
        let mut text = format!("Connected: {}.", list.join(", "));
        if st.playing > 0 {
            text += &format!(
                " Sound in {} {}.",
                st.playing,
                if st.playing == 1 { "tab" } else { "tabs" }
            );
        }
        for (site, unread) in &st.chats {
            let name = crate::bridge::chat_label(site);
            match unread {
                Some(n) if *n > 0 => text += &format!(" {name}: {n} unread."),
                _ => text += &format!(" {name} is open."),
            }
        }
        if !st.outdated.is_empty() {
            text += &format!(
                " The extension in {} is older than this app: update it in the browser (an extension from a store updates by itself, which can take a day), or show the extension files and reload it. Until then the newer commands will not work.",
                st.outdated.join(", ")
            );
        }
        return text;
    }
    if let Some(e) = st.errors.first() {
        return format!("No browser connected yet. Could not register with a browser: {e}");
    }
    if st.registered.is_empty() {
        return "No browser connected yet, and no supported browser was found (Flatpak and Snap browsers cannot be reached).".into();
    }
    format!(
        "No browser connected yet. Ready for: {}. Add the extension below.",
        st.registered.join(", ")
    )
}

/// What the OS calls a desktop: a Space on macOS, a virtual desktop on Windows, a workspace on Linux.
fn desktop_noun() -> &'static str {
    match crate::platform::OS {
        crate::platform::Os::Mac => "Space",
        crate::platform::Os::Windows => "virtual desktop",
        crate::platform::Os::Linux => "workspace",
    }
}

/// Title of the panel that holds the [`DesktopMode`] choices.
fn desktops_title() -> &'static str {
    match crate::platform::OS {
        crate::platform::Os::Mac => "Other Spaces",
        crate::platform::Os::Windows => "Other desktops",
        crate::platform::Os::Linux => "Other workspaces",
    }
}

/// How a new window of an app that already runs is opened, for the note under the switch of the
/// "Open app" choice.
fn new_window_hint() -> &'static str {
    match crate::platform::OS {
        crate::platform::Os::Mac => {
            "A new window brings the app forward and presses Cmd+N, so it works in apps that use that shortcut."
        }
        crate::platform::Os::Windows | crate::platform::Os::Linux => {
            "A new window starts the app again, which most apps answer with a new window."
        }
    }
}

/// The text of one [`DesktopMode`] choice.
fn desktop_mode_label(mode: DesktopMode) -> String {
    let noun = desktop_noun();
    match mode {
        DesktopMode::SwitchToApp => format!("Switch to the {noun} where the app is"),
        DesktopMode::BringToCurrent => {
            format!("Bring the app's window to this {noun} (experimental)")
        }
        DesktopMode::DoNothing => format!("Do nothing: open the app on this {noun}, as before"),
    }
}

impl App {
    /// Draws the Behavior tab: a switch between its pages, then the panels of the page that is
    /// chosen. Widgets edit `self.edit`, so nothing changes until Save.
    pub(in crate::ui::settings) fn behavior_tab(&mut self, ui: &mut egui::Ui) {
        let accent = rgb(self.edit.accent);
        // the pages are chosen with a switch of icons that floats over the bottom of the page
        let items: Vec<(char, String)> = BehaviorPage::ALL
            .iter()
            .map(|p| (p.icon(), format!("{}: {}", p.label(), p.hint())))
            .collect();
        let at = BehaviorPage::ALL
            .iter()
            .position(|p| *p == self.ed.behavior_page)
            .unwrap_or(0);
        let view = ui.clip_rect();
        let mut picked = None;
        egui::Area::new(egui::Id::new("behavior_pages"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(egui::pos2(view.center().x, view.max.y - 20.0))
            .constrain(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(pal().card)
                    .inner_margin(egui::Margin::same(1))
                    .stroke(egui::Stroke::new(1.0, pal().border))
                    .corner_radius(PILL)
                    .shadow(popup_shadow())
                    .show(ui, |ui| {
                        picked = icon_switch(ui, &items, at, accent, pal().card, 40.0);
                    });
            });
        if let Some(i) = picked {
            self.ed.behavior_page = BehaviorPage::ALL[i];
        }
        match self.ed.behavior_page {
            BehaviorPage::Input => self.behavior_input(ui, accent),
            BehaviorPage::Look => self.behavior_look(ui, accent),
            BehaviorPage::Apps => self.behavior_apps(ui, accent),
            BehaviorPage::System => self.behavior_system(ui, accent),
            BehaviorPage::Smart => self.behavior_smart(ui, accent),
        }
        // room under the last panel for the floating switch
        ui.add_space(100.0);
    }

    /// The "Input" page of the Behavior tab: trigger button and timings, the side buttons and the trackpad.
    fn behavior_input(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let cfg = &mut self.edit;
        panel(ui, "Trigger", |ui| {
            demo::hold_demo(ui, accent, cfg.pie_hold_ms, cfg.settings_hold_ms, cfg.flick);
            let name = |b: i64| match b {
                2 => "Middle button",
                5 => "Extra button 6",
                6 => "Extra button 7",
                _ => "Extra button 8",
            };
            // the pie needs one way to open: the switch is locked while the mouse is the only one
            let can_switch = !cfg.mouse_trigger || cfg.has_other_trigger();
            ui.add_enabled_ui(can_switch, |ui| {
                toggle_row(
                    ui,
                    &mut cfg.mouse_trigger,
                    "Open the pie with the mouse",
                    "Off: the mouse button is left to your apps and the pie opens only with the keyboard or the trackpad. It cannot be turned off while it is the only way to open the pie: set Keyboard or Trackpad first.",
                    accent,
                );
            });
            ui.add_enabled_ui(cfg.mouse_trigger, |ui| {
            row(
                ui,
                "Trigger button",
                "The mouse button you hold to open the pie. A trackpad has its own hold in the Trackpad section.",
                |ui| {
                    let buttons = crate::platform::OS.trigger_buttons();
                    let labels: Vec<&str> = buttons.iter().map(|&b| name(b)).collect();
                    let at = buttons
                        .iter()
                        .position(|&b| b == cfg.trigger_button)
                        .unwrap_or(0);
                    if let Some(i) = select(ui, 190.0, name(cfg.trigger_button), &labels, at) {
                        cfg.trigger_button = buttons[i];
                    }
                },
            );
            });
            slider_row(
                ui,
                "Hold to open the pie",
                &mut cfg.pie_hold_ms,
                50..=1500,
                " ms",
                accent,
            );
            toggle_row(
                ui,
                &mut cfg.settings_by_hold,
                "Open settings by holding",
                "Keep the trigger held in the center of the pie to open Settings. Only the top ring of the pie that a hold opened counts. Off by default: use Space instead.",
                accent,
            );
            ui.add_enabled_ui(cfg.settings_by_hold, |ui| {
                slider_row(
                    ui,
                    "Hold to open settings",
                    &mut cfg.settings_hold_ms,
                    500..=4000,
                    " ms",
                    accent,
                );
            });
            toggle_row(
                ui,
                &mut cfg.settings_by_space,
                "Open settings with Space",
                "Press Space while a pie is open: any ring, a submenu or the pie of an app. The key is not sent to the app under the pie.",
                accent,
            );
            ui.add_enabled_ui(cfg.settings_by_space, |ui| {
                row(
                    ui,
                    "Presses of Space",
                    "One press, or two in quick succession (within half a second).",
                    |ui| {
                        let labels = ["One press", "Two presses"];
                        let at = usize::from(cfg.settings_space_presses.clamp(1, 2)) - 1;
                        if let Some(i) = select(ui, 190.0, labels[at], &labels, at) {
                            cfg.settings_space_presses = i as u8 + 1;
                        }
                    },
                );
            });
            toggle_row(
                ui,
                &mut cfg.esc_lock,
                "Lock with Esc",
                "Press Esc while a pie is open to lock CursorPie: the pie closes and, for the mouse trigger and the trackpad alike, a press opens no pie (the click goes to the app). \
                 While it is locked, hold the trigger and press Esc to unlock. The key is only taken in those two moments. Kept in memory: restarting CursorPie unlocks it.",
                accent,
            );
            toggle_row(
                ui,
                &mut cfg.flick,
                "Open the pie instantly when I drag",
                "Disables middle-drag in apps.",
                accent,
            );
        });
        panel(ui, "Side buttons", |ui| {
            demo::side_demo(
                ui,
                accent,
                rgb(cfg.inactive_color),
                cfg.side_default,
                cfg.right_click_switch,
                cfg.side_indicator,
            );
            note(
                ui,
                "In an app that has its own pie, the side buttons follow:",
            );
            choice_row(
                ui,
                &mut cfg.side_default,
                SideTarget::App,
                "The app's pie",
                "",
                accent,
            );
            choice_row(
                ui,
                &mut cfg.side_default,
                SideTarget::General,
                "The general pie",
                "",
                accent,
            );
            toggle_row(
                ui,
                &mut cfg.side_adopt,
                "Follow the pie I choose a mode in",
                "Choosing a side-button mode in a pie makes the side buttons follow that pie.",
                accent,
            );
            toggle_row(
                ui,
                &mut cfg.side_forget,
                "Forget that choice on another app",
                "When I switch to another app.",
                accent,
            );
            toggle_row(
                ui,
                &mut cfg.right_click_switch,
                "Right-click switches the pie",
                "While the pie is open, right-click switches which pie the side buttons follow.",
                accent,
            );
            toggle_row(
                ui,
                &mut cfg.side_indicator,
                "Color the pie ring",
                "Accent = the side buttons follow this pie; the other color = the other pie.",
                accent,
            );
            row_wide(ui, "Other-pie color", "", 40.0, |ui| {
                ui.color_edit_button_srgb(&mut cfg.inactive_color);
            });
            slider_row(
                ui,
                &format!(
                    "Show the pie after switching ({})",
                    crate::platform::OS.tray_name()
                ),
                &mut cfg.preview_ms,
                0..=2000,
                " ms",
                accent,
            );
        });
        keyboard_panel(ui, cfg, &mut self.ed, accent);
        if crate::platform::OS.has_trackpad() {
            trackpad_panel(ui, &mut self.edit, accent, crate::tap::touch_status());
        }
    }

    /// The "Look" page of the Behavior tab: the look of the pie and the notice on the screen.
    fn behavior_look(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let cfg = &mut self.edit;
        let session = self.ed.session;
        panel(ui, "Look & feel", |ui| {
            let look = demo::LookPie {
                accent,
                labels: cfg.show_labels,
                center_icon: cfg.center_app_icon,
                app_icon: cfg.app_icon_style,
                material: Material::of(cfg),
                outline: cfg.outline(),
            };
            demo::look_demo(ui, look, cfg.pie_size);
            row_wide(ui, "Appearance", "Settings and the pie.", 300.0, |ui| {
                let modes = [
                    (Appearance::System, symbols::MONITOR, "System"),
                    (Appearance::Light, symbols::SUN, "Light"),
                    (Appearance::Dark, symbols::MOON, "Dark"),
                ];
                let items: Vec<(Option<char>, &str)> = modes
                    .iter()
                    .map(|&(_, icon, label)| (Some(icon), label))
                    .collect();
                let at = modes
                    .iter()
                    .position(|m| m.0 == cfg.appearance)
                    .unwrap_or(0);
                if let Some(i) = segmented(ui, &items, at) {
                    cfg.appearance = modes[i].0;
                }
            });
            theme_picker(ui, session, &cfg.ui_theme, accent);
            theme_files(ui);
            slider_row(
                ui,
                "Pie size",
                &mut cfg.pie_size,
                140.0..=360.0,
                " px",
                accent,
            );
            row_wide(ui, "Accent color", "", 330.0, |ui| {
                accent_picker(ui, &mut cfg.accent)
            });
            // the colors of the appearance in use: the light and the dark ones are kept apart
            let dark = crate::ui::draw::dark();
            let at = usize::from(dark);
            let mode = cfg.theme.mode_mut(dark);
            section_title(
                ui,
                if dark {
                    "Colors of the dark appearance"
                } else {
                    "Colors of the light appearance"
                },
            );
            row_wide(ui, "Page background", "Behind the panels.", 260.0, |ui| {
                swatch_picker(ui, &mut mode.page, swatches().pages[at])
            });
            row_wide(ui, "Panels", "The cards and popups.", 260.0, |ui| {
                swatch_picker(ui, &mut mode.panel, swatches().panels[at])
            });
            row_wide(
                ui,
                "Sidebar",
                "The column with the sections.",
                260.0,
                |ui| swatch_picker(ui, &mut mode.sidebar, swatches().sidebars[at]),
            );
            row_wide(ui, "Text", "Kept readable on every surface.", 260.0, |ui| {
                swatch_picker(ui, &mut mode.text, swatches().texts[at])
            });
            toggle_row(
                ui,
                &mut cfg.sound,
                "Play a soft tick",
                "When the selection changes.",
                accent,
            );
            toggle_row(
                ui,
                &mut cfg.show_labels,
                "Show the slice name in a pill",
                "The pill shows the name and icon of the slice under the pointer. Off: icons only.",
                accent,
            );
            toggle_row(
                ui,
                &mut cfg.center_app_icon,
                "Show the app's icon in the center",
                "In an app's own pie.",
                accent,
            );
            toggle_row(
                ui,
                &mut cfg.submenu_trail,
                "Submenus keep a trail (web mode)",
                "The pie you came from shrinks to a small node showing its center icon (the CursorPie mark when it has none), on a thread to the submenu. Every level you left stays as a node on an arc around it, in the order you opened them (the nearest is the last one, the arrows point toward where you are): move the pointer onto one to return straight to that pie. Off: the classic mode, a submenu replaces the pie.",
                accent,
            );
        });
        panel(ui, "Submenu trail (web mode)", |ui| {
            demo::trail_demo(
                ui,
                accent,
                cfg.trail_shape(),
                cfg.trail_thread,
                f32::from(cfg.trail_glide) / 100.0,
                cfg.submenu_trail,
            );
            // these only act while the web mode is on
            ui.add_enabled_ui(cfg.submenu_trail, |ui| {
                let (reach, node, shrink, fan, glide) = (
                    TRAIL_REACH_RANGE,
                    TRAIL_NODE_RANGE,
                    TRAIL_SHRINK_RANGE,
                    TRAIL_FAN_RANGE,
                    TRAIL_GLIDE_RANGE,
                );
                slider_row(
                    ui,
                    "Distance",
                    &mut cfg.trail_reach,
                    reach.0..=reach.1,
                    " %",
                    accent,
                );
                slider_row(
                    ui,
                    "Node size",
                    &mut cfg.trail_node,
                    node.0..=node.1,
                    " %",
                    accent,
                );
                slider_row(
                    ui,
                    "Older nodes keep",
                    &mut cfg.trail_shrink,
                    shrink.0..=shrink.1,
                    " %",
                    accent,
                );
                slider_row(
                    ui,
                    "Spacing",
                    &mut cfg.trail_fan,
                    fan.0..=fan.1,
                    "°",
                    accent,
                );
                slider_row(
                    ui,
                    "Glide speed",
                    &mut cfg.trail_glide,
                    glide.0..=glide.1,
                    " %",
                    accent,
                );
                toggle_row(
                    ui,
                    &mut cfg.trail_thread,
                    "Show the thread",
                    "The line, with small arrows, that joins the nodes to the pie. Off: only the nodes.",
                    accent,
                );
                let mut reset = false;
                row(
                    ui,
                    "Defaults",
                    "Distance, size, spacing, thread and speed as CursorPie ships them.",
                    |ui| {
                        reset = button(
                            ui,
                            Look::Soft,
                            Some(symbols::ARROW_COUNTER_CLOCKWISE),
                            "Reset",
                        )
                        .clicked();
                    },
                );
                if reset {
                    let d = crate::config::Config::default();
                    cfg.trail_reach = d.trail_reach;
                    cfg.trail_node = d.trail_node;
                    cfg.trail_shrink = d.trail_shrink;
                    cfg.trail_fan = d.trail_fan;
                    cfg.trail_thread = d.trail_thread;
                    cfg.trail_glide = d.trail_glide;
                }
            });
        });
        panel(ui, "Pie material", |ui| {
            // the pies are the choice: click the one you like
            let styles = [
                (
                    PieStyle::Solid,
                    "Solid",
                    "Opaque slices that follow the light or dark appearance.",
                ),
                (
                    PieStyle::Glass,
                    "Glass",
                    "See-through and frosted, always smoked dark.",
                ),
                (
                    PieStyle::GenZ,
                    "Gen Z",
                    "Thick outlines and hard shadows, like the website.",
                ),
            ];
            let tiles = styles.map(|(style, name, hint)| demo::Tile {
                name,
                hint,
                material: Material::styled(style, cfg),
                chosen: style == cfg.pie_style,
            });
            if let Some(i) = demo::tiles_demo(ui, "material", accent, cfg.outline(), &tiles) {
                cfg.pie_style = styles[i].0;
            }
            if cfg.pie_style == PieStyle::Glass {
                slider_row(ui, "Clearness", &mut cfg.glass_clear, 0..=100, " %", accent);
                slider_row(ui, "Frost", &mut cfg.glass_frost, 0..=100, " %", accent);
                slider_row(ui, "Shine", &mut cfg.glass_shine, 0..=100, " %", accent);
                if crate::ui::pie::liquid::AVAILABLE {
                    toggle_row(
                        ui,
                        &mut cfg.glass_liquid,
                        "Liquid optics",
                        "Draw the glass with the bevel, the dispersion and the moving light of rust-glass. The tiles above stay painted. Turns itself off where there is no usable GPU.",
                        accent,
                    );
                }
            }
        });
        panel(ui, "Pie shape", |ui| {
            let name = if cfg.pie_custom_shape {
                format!("{} sides, {} % round", cfg.pie_sides, cfg.pie_round)
            } else {
                "Circle".to_owned()
            };
            let tile = demo::Tile {
                name: &name,
                hint: "The shape of your pie.",
                material: Material::of(cfg),
                chosen: false,
            };
            demo::tiles_demo(ui, "shape", accent, cfg.outline(), &[tile]);
            row_wide(
                ui,
                "Shape",
                "A circle, or a polygon with rounded corners: set its sides, how round its corners are and how it is turned.",
                230.0,
                |ui| {
                    let items = [
                        (Some(symbols::CIRCLE_DASHED), "Circle"),
                        (Some(symbols::DIAMOND), "Custom"),
                    ];
                    if let Some(i) = segmented(ui, &items, usize::from(cfg.pie_custom_shape)) {
                        cfg.pie_custom_shape = i == 1;
                    }
                },
            );
            ui.add_enabled_ui(cfg.pie_custom_shape, |ui| {
                let sides = PIE_SIDES_RANGE.0..=PIE_SIDES_RANGE.1;
                slider_row(ui, "Sides", &mut cfg.pie_sides, sides, "", accent);
                slider_row(
                    ui,
                    "Corner roundness",
                    &mut cfg.pie_round,
                    0..=100,
                    " %",
                    accent,
                );
                slider_row(
                    ui,
                    "Rotation",
                    &mut cfg.pie_turn,
                    0..=PIE_TURN_MAX,
                    "°",
                    accent,
                );
            });
        });
        panel(ui, "App icon in the pie", |ui| {
            demo::app_icon_demo(ui, accent, cfg.app_icon_style, cfg.center_app_icon);
            ui.add_enabled_ui(cfg.center_app_icon, |ui| {
                choice_row(
                    ui,
                    &mut cfg.app_icon_style,
                    AppIconStyle::Glyph,
                    "One color",
                    "A silhouette of the icon in the ink of the pie, like the other icons.",
                    accent,
                );
                choice_row(
                    ui,
                    &mut cfg.app_icon_style,
                    AppIconStyle::Color,
                    "Full color",
                    "The app's own icon, in its own colors.",
                    accent,
                );
            });
            ui.add_enabled_ui(cfg.center_app_icon, |ui| {
                ui.add_space(GAP / 2.0);
                section_title(ui, "Shadow under the icon");
                choice_row(
                    ui,
                    &mut cfg.app_icon_shadow,
                    IconShadow::Auto,
                    "Automatic",
                    "A soft shadow on a plain light center, none where the icon already stands out.",
                    accent,
                );
                choice_row(
                    ui,
                    &mut cfg.app_icon_shadow,
                    IconShadow::Soft,
                    "Soft",
                    "Always a light shadow.",
                    accent,
                );
                choice_row(
                    ui,
                    &mut cfg.app_icon_shadow,
                    IconShadow::Strong,
                    "Strong",
                    "A deeper shadow for pale icons on a white center.",
                    accent,
                );
                choice_row(
                    ui,
                    &mut cfg.app_icon_shadow,
                    IconShadow::Off,
                    "None",
                    "No shadow.",
                    accent,
                );
            });
            if !cfg.center_app_icon {
                note(
                    ui,
                    "Off: turn on \"Show the app's icon in the center\" under Look & feel to choose.",
                );
            }
        });
        panel(ui, "Action notice", |ui| {
            toggle_row(
                ui,
                &mut cfg.hud,
                "Show what CursorPie does",
                "A small notice on the screen when an app opens, a link opens, a shortcut is sent or a flow runs.",
                accent,
            );
            if cfg.hud {
                hud_preview(ui, cfg);
                row_wide(
                    ui,
                    "Position",
                    "On the display the pointer is on.",
                    300.0,
                    |ui| {
                        let places = [
                            (HudPosition::Bottom, symbols::ARROW_DOWN, "Bottom"),
                            (HudPosition::Top, symbols::ARROW_UP, "Top"),
                            (HudPosition::Cursor, symbols::CURSOR_CLICK, "Pointer"),
                        ];
                        let items: Vec<(Option<char>, &str)> = places
                            .iter()
                            .map(|&(_, icon, label)| (Some(icon), label))
                            .collect();
                        let at = places
                            .iter()
                            .position(|m| m.0 == cfg.hud_position)
                            .unwrap_or(0);
                        if let Some(i) = segmented(ui, &items, at) {
                            cfg.hud_position = places[i].0;
                        }
                    },
                );
                slider_row(
                    ui,
                    "Stays on screen",
                    &mut cfg.hud_ms,
                    crate::config::HUD_MS_MIN..=3000,
                    " ms",
                    accent,
                );
                slider_row(
                    ui,
                    "Size",
                    &mut cfg.hud_size,
                    crate::config::HUD_SIZE_MIN..=crate::config::HUD_SIZE_MAX,
                    "%",
                    accent,
                );
            }
        });
    }

    /// The "Apps" page of the Behavior tab: which pie opens for which app, how apps are found and the desktops.
    fn behavior_apps(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let tx = self.tx.clone();
        let cfg = &mut self.edit;
        panel(ui, "Pie of the app in front", |ui| {
            demo::gesture_demo(ui, accent, cfg.app_gesture, cfg.double_click_ms);
            choice_row(
                ui,
                &mut cfg.app_gesture,
                AppGesture::DoubleClick,
                "Double-click opens the app's pie",
                "Hold opens the general pie; double-click opens the pie of the app (e.g. Photoshop).",
                accent,
            );
            choice_row(
                ui,
                &mut cfg.app_gesture,
                AppGesture::Merged,
                "Classic",
                "Hold opens the app's own pie if it has one.",
                accent,
            );
            if cfg.app_gesture == AppGesture::DoubleClick {
                slider_row(
                    ui,
                    "Double-click speed",
                    &mut cfg.double_click_ms,
                    150..=500,
                    " ms",
                    accent,
                );
            }
        });
        panel(ui, "App detection", |ui| {
            demo::target_demo(ui, accent, cfg.target_app, cfg.focus_target);
            choice_row(
                ui,
                &mut cfg.target_app,
                TargetApp::UnderCursor,
                "The app under the pointer",
                "No need to click its window first.",
                accent,
            );
            choice_row(
                ui,
                &mut cfg.target_app,
                TargetApp::Focused,
                "The app in front",
                "The one with keyboard focus.",
                accent,
            );
            ui.add_enabled_ui(cfg.target_app == TargetApp::UnderCursor, |ui| {
                toggle_row(
                    ui,
                    &mut cfg.focus_target,
                    "Bring that app to the front first",
                    "Before a slice or side button sends it a shortcut.",
                    accent,
                );
            });
        });
        panel(ui, "Open app and web page slices", |ui| {
            demo::open_choice_demo(ui, accent, cfg.open_app_choice);
            toggle_row(
                ui,
                &mut cfg.open_app_choice,
                "Choose between a new window and the open app or page",
                "When the app already runs, hovering its slice shows two round badges beside it: a green + (new window) and a yellow one with a square (the app that is open). A web link gets the same badges only with the browser extension below.",
                accent,
            );
            note(
                ui,
                if cfg.open_app_choice {
                    "Release on the half of the slice nearer a badge to pick it: the green + is on the side where the slice starts, the yellow one on the side where it ends. An app that is not running, or a page that is not open, is simply opened."
                } else {
                    "Off: an Open app slice always opens the app, or goes to it when it runs, as before."
                },
            );
            if cfg.open_app_choice {
                note(ui, new_window_hint());
            }
        });
        panel(ui, "Browser extension (optional)", |ui| {
            toggle_row(
                ui,
                &mut cfg.browser_bridge,
                "Know which web pages are open, and control the browser",
                "CursorPie carries a small extension for Firefox and Chromium browsers (Chrome, Edge, Brave, Vivaldi). With it, an Open URL slice with an http or https link shows the two badges when that page is open, goes to that very tab, and opens a real new window. It also lets a Browser slice play, pause and skip songs, switch and close tabs, and move around WhatsApp Web and Telegram Web. Off, or without the extension, an Open URL slice just opens its link and a Browser slice tells you it cannot reach a browser.",
                accent,
            );
            if cfg.browser_bridge {
                let st = crate::bridge::status();
                note(ui, &bridge_status_text(&st));
                // one button per installed browser that has no extension connected yet
                let todo: Vec<&'static str> = st
                    .registered
                    .iter()
                    .copied()
                    .filter(|b| !st.browsers.iter().any(|(c, _)| c == b))
                    .collect();
                let said = egui::Id::new("bridge_setup_said");
                if !todo.is_empty() {
                    actions(ui, |ui| {
                        for name in &todo {
                            if button(
                                ui,
                                Look::Primary(accent),
                                Some(symbols::FOLDER_OPEN),
                                &crate::bridge::setup::button_label(name),
                            )
                            .clicked()
                            {
                                let text = match crate::bridge::setup::start(name) {
                                    Ok(how) => crate::bridge::setup::started_text(name, &how),
                                    Err(e) => {
                                        let _ = tx.send(crate::msg::Msg::ExportFailed {
                                            what: "Browser extension files".into(),
                                            reason: crate::config::describe_io_error(&e),
                                        });
                                        String::new()
                                    }
                                };
                                ui.ctx().data_mut(|d| d.insert_temp(said, text));
                                ui.ctx().request_repaint();
                            }
                        }
                    });
                    let text: String = ui.ctx().data(|d| d.get_temp(said)).unwrap_or_default();
                    if !text.is_empty() {
                        note(ui, &text);
                    }
                    note(ui, BRIDGE_INSTALL_HELP);
                }
                actions(ui, |ui| {
                    if button(
                        ui,
                        Look::Soft,
                        Some(symbols::FOLDER_OPEN),
                        "Show the extension files",
                    )
                    .clicked()
                        && let Err(e) = crate::bridge::extension::export_and_show()
                    {
                        eprintln!("CursorPie: could not write the browser extension: {e}");
                        let _ = tx.send(crate::msg::Msg::ExportFailed {
                            what: "Browser extension files".into(),
                            reason: crate::config::describe_io_error(&e),
                        });
                        ui.ctx().request_repaint();
                    }
                });
                toggle_row(
                    ui,
                    &mut cfg.extension_panels,
                    "Let the browser extension show panels",
                    "A panel is a small window of CursorPie with a list, a box or buttons. With this on, the extension's own commands (Panels: pick a tab from a list, ask for a word then go to that tab, a media menu...) and other code of the extension can ask you something on the desktop and get your answer. The panel shows what the extension wrote in it, such as the titles of your open tabs, only on screen and only for you; nothing is saved or sent anywhere. Off, those commands say that panels are switched off.",
                    accent,
                );
                toggle_row(
                    ui,
                    &mut cfg.flowhub_install,
                    "Let Flow Hub install flows",
                    "The Flow Hub page of the CursorPie website has an Install button for each flow. With the extension, the button hands the flow to CursorPie, which shows what it can do and asks you first; only after you press Install is it added, as a new flow. Nothing runs by itself: a flow runs only when you give it to a slice. Off, the button just downloads the file and you import it from Settings > Flow.",
                    accent,
                );
            } else {
                note(
                    ui,
                    "Nothing is installed or listened to while this is off. The extension only talks to CursorPie on this computer (the address of the pages that are open, how many tabs make sound, how many chats wait, the answer to a command); it sends nothing over the network.",
                );
            }
        });
        panel(ui, "Panels of flows", |ui| {
            toggle_row(
                ui,
                &mut cfg.panels,
                "Let flows show panels",
                "An Ask block in Panel mode shows a small window of CursorPie with the fields, lists and buttons the flow describes, and the flow gets what you entered. An Update panel block opens a progress panel of its own. Off, those blocks fail with a note that panels are switched off and the flow goes on.",
                accent,
            );
            if cfg.panels {
                toggle_row(
                    ui,
                    &mut cfg.progress_panel,
                    "Show a progress panel for long runs",
                    "When a flow, a pause or a sequence takes more than a couple of seconds, a small panel shows a bar, the step that is running (Waiting, Running command, Round 2/10) and a Stop button that ends the run. Quick runs never show it. A run that presses keys keeps the small notice instead on macOS and Linux, because a window may take the keyboard from the app those keys are for. Off, long runs only have the small notice.",
                    accent,
                );
            }
        });
        panel(ui, desktops_title(), |ui| {
            let mode = cfg.desktop_mode.effective(crate::platform::OS);
            demo::desktop_demo(ui, accent, mode, desktop_noun());
            note(
                ui,
                &format!(
                    "An 'Open app' slice may open an app whose window is on another {}.",
                    desktop_noun()
                ),
            );
            for &mode in crate::platform::OS.desktop_modes() {
                choice_row(
                    ui,
                    &mut cfg.desktop_mode,
                    mode,
                    &desktop_mode_label(mode),
                    "",
                    accent,
                );
            }
        });
    }

    /// The "System" page of the Behavior tab: startup and memory.
    fn behavior_system(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let cfg = &mut self.edit;
        panel(ui, "Startup", |ui| {
            toggle_row(
                ui,
                &mut cfg.launch_at_login,
                "Launch at login",
                crate::platform::OS.startup_hint(),
                accent,
            );
        });
        panel(ui, "Memory", |ui| {
            demo::memory_demo(ui, accent, cfg.sleep_after_s != 0, cfg.sleep_after_s);
            let mut on = cfg.sleep_after_s != 0;
            if toggle_row(
                ui,
                &mut on,
                "Free memory while idle",
                "After this long without a pie or Settings, the editor's working copy and the cached icons of your other pies are dropped. They are loaded again when you press the trigger; the icons of your general pie stay, so it opens just as fast.",
                accent,
            )
            .changed()
            {
                cfg.sleep_after_s = if on { 60 } else { 0 };
            }
            if cfg.sleep_after_s != 0 {
                slider_row(
                    ui,
                    "Idle time before freeing",
                    &mut cfg.sleep_after_s,
                    10..=600,
                    " s",
                    accent,
                );
            }
        });
    }
}

/// What the last scan found, for the line under the Scan button; `None` before the first scan.
/// `on` is the state of the switch now.
fn scan_text(os: Os, scanned: Option<usize>, on: bool) -> Option<String> {
    let name = if os == Os::Windows {
        "precision touchpad"
    } else if os == Os::Linux {
        "touchpad"
    } else {
        "trackpad"
    };
    scanned.map(|n| match (n, on) {
        (0, _) if os == Os::Windows => {
            "Scan: no precision touchpad found. A touchpad that Windows treats as a plain mouse cannot be read."
                .to_string()
        }
        (0, _) => format!("Scan: no {name} found."),
        (n, true) => format!(
            "Scan: {n} {name}{} found. The hold is on; press Save to keep it.",
            if n == 1 { "" } else { "s" }
        ),
        (n, false) => format!(
            "Scan: {n} {name}{} found. Turn the switch on to use it.",
            if n == 1 { "" } else { "s" }
        ),
    })
}

/// The line under the Trackpad switch: what the touch source found.
fn trackpad_status_text(on: bool, status: crate::tap::TouchStatus) -> String {
    trackpad_status_text_for(crate::platform::OS, on, status)
}

/// [`trackpad_status_text`] for an OS (so the tests can say what each one tells).
fn trackpad_status_text_for(os: Os, on: bool, status: crate::tap::TouchStatus) -> String {
    use crate::tap::TouchStatus::*;
    let windows = os == Os::Windows;
    let linux = os == Os::Linux;
    match (on, status) {
        (false, _) if linux => "Off. The touchpad is not read.".into(),
        (false, _) if windows => "Off. Nothing is registered with Windows.".into(),
        (false, _) => "Off. The system's touch interface is not loaded.".into(),
        (true, Off) => "Starts when you press Save.".into(),
        (true, Unavailable) if linux => {
            "Touchpads cannot be read here (no /dev/input).".into()
        }
        (true, Unavailable) if windows => {
            "Windows refused to deliver touchpad input to CursorPie.".into()
        }
        (true, Unavailable) => "Trackpad support is not available on this macOS.".into(),
        (true, NoDevice) if windows => {
            "No precision touchpad found. A touchpad that Windows treats as a plain mouse cannot be read."
                .into()
        }
        (true, NoDevice) => "No trackpad found.".into(),
        (true, NoPermission { devices }) => format!(
            "{} found, but this user may not read it. Add yourself to the `input` group \
             (sudo usermod -aG input $USER) and log in again.",
            if devices == 1 {
                "A touchpad".to_string()
            } else {
                format!("{devices} touchpads")
            }
        ),
        (true, Ready { devices, built_in }) if linux => {
            let _ = built_in;
            if devices == 1 {
                "Touchpad found.".into()
            } else {
                format!("{devices} touchpads found.")
            }
        }
        (true, Ready { devices, built_in }) => {
            let what = if windows && devices == 1 {
                "Precision touchpad".to_string()
            } else if windows {
                format!("{devices} precision touchpads")
            } else if devices == 1 && built_in {
                "Built-in trackpad".to_string()
            } else if devices == 1 {
                "Trackpad".to_string()
            } else {
                format!("{devices} trackpads")
            };
            if windows {
                format!("{what} found.")
            } else {
                format!(
                    "{what} found. Haptics follow the system's \"Force Click and haptic feedback\" setting."
                )
            }
        }
    }
}

fn touch_click_label(a: TouchClickAction) -> &'static str {
    match a {
        TouchClickAction::SwitchPie => "Switch the pie (like right-click)",
        TouchClickAction::PickHovered => "Pick the hovered mode",
        TouchClickAction::Nothing => "Do nothing",
    }
}

/// The Trackpad panel (macOS, Windows and Linux X11): hold with fingers to open the pie, one more finger clicks
/// to switch the mode, haptic ticks (macOS only). Everything is off until the switch is on.
/// What a mode of the keyboard trigger is called.
fn key_mode_label(m: KeyPieMode) -> &'static str {
    match m {
        KeyPieMode::Auto => "Tap or hold",
        KeyPieMode::Hold => "Hold",
        KeyPieMode::Toggle => "Press once",
    }
}

/// What the Settings window says about the keyboard trigger on this system.
fn keyboard_status_text(os: Os, wayland: bool, on: bool) -> Option<&'static str> {
    if wayland {
        return Some(
            "Not available in a Wayland session: the desktop does not let a program read keys while another app has the focus. \
             Use the mouse trigger or the trackpad hold instead.",
        );
    }
    if !on {
        return None;
    }
    Some(match os {
        Os::Windows => {
            "The combination is taken by CursorPie: the app never receives it. Avoid Alt-only modifiers where a bare Alt press would open a menu."
        }
        Os::Linux => {
            "The combination is grabbed from the desktop (a shortcut that another program already holds cannot be used). While a pie stays open the keyboard belongs to it."
        }
        _ => "The combination is taken by CursorPie: the app never receives it.",
    })
}

/// The "Keyboard" panel: key combinations that open the pie where the pointer is.
fn keyboard_panel(ui: &mut egui::Ui, cfg: &mut Config, ed: &mut Ed, accent: Color32) {
    let wayland = crate::platform::linux::wayland::active();
    panel(ui, "Keyboard", |ui| {
        note(
            ui,
            "Open the pie with a key combination instead of holding a button or a finger. Move the pointer \
             (mouse or trackpad) to a slice, then let go of the key, or click or tap to choose. Esc closes the pie \
             without running anything. A combination needs at least one modifier.",
        );
        let mut combo = |ui: &mut egui::Ui, label: &str, hint: &str, slot: Slot| {
            let current = if slot == Slot::KeyPieApp {
                cfg.key_trigger_app
            } else {
                cfg.key_trigger
            };
            let recording = ed.recording.as_ref().is_some_and(|r| r.slot == slot);
            row(ui, label, hint, |ui| {
                let mut toggle = false;
                match current {
                    Some(sc) => {
                        if button(ui, Look::Soft, Some(symbols::X_CIRCLE), "Clear")
                            .on_hover_text("Turn this combination off")
                            .clicked()
                        {
                            if slot == Slot::KeyPieApp {
                                cfg.key_trigger_app = None;
                            } else {
                                cfg.key_trigger = None;
                            }
                        }
                        toggle |= shortcut_button(ui, &sc, recording, accent).clicked();
                    }
                    None if recording => {
                        toggle |= shortcut_button(ui, &Shortcut::new(0, 0), true, accent).clicked();
                    }
                    None => {
                        toggle |= button(
                            ui,
                            Look::Soft,
                            Some(symbols::KEYBOARD),
                            "Set a combination\u{2026}",
                        )
                        .clicked();
                    }
                }
                if toggle {
                    ed.toggle_key_trigger_rec(slot);
                }
            });
        };
        combo(
            ui,
            "Open the pie",
            "The pie a hold of the mouse trigger opens.",
            Slot::KeyPie,
        );
        combo(
            ui,
            "Open the pie of the app",
            "The pie of the app in front (what a double-click of the trigger opens), or the general pie when the app has none.",
            Slot::KeyPieApp,
        );
        let any = cfg.key_trigger.is_some() || cfg.key_trigger_app.is_some();
        ui.add_enabled_ui(any, |ui| {
            row(
                ui,
                "How it works",
                "Tap or hold: a quick tap leaves the pie open, holding it longer runs the slice when you let go. \
                 Hold: let go to run the slice. Press once: the pie stays open until you click, tap, press the combination again or Esc.",
                |ui| {
                    let all = [KeyPieMode::Auto, KeyPieMode::Hold, KeyPieMode::Toggle];
                    let labels: Vec<&str> = all.iter().map(|&m| key_mode_label(m)).collect();
                    let at = all
                        .iter()
                        .position(|&m| m == cfg.key_trigger_mode)
                        .unwrap_or(0);
                    if let Some(i) = select(ui, 190.0, key_mode_label(cfg.key_trigger_mode), &labels, at) {
                        cfg.key_trigger_mode = all[i];
                    }
                },
            );
        });
        if let Some(t) = keyboard_status_text(crate::platform::OS, wayland, any) {
            note(ui, t);
        }
    });
}

fn trackpad_panel(
    ui: &mut egui::Ui,
    cfg: &mut Config,
    accent: Color32,
    status: crate::tap::TouchStatus,
) {
    let os = crate::platform::OS;
    panel(ui, "Trackpad", |ui| {
        note(
            ui,
            if os == Os::Linux {
                "Touch and hold on the touchpad to open the pie, move the finger to a slice, lift to run it. \
                 The touchpad is read from /dev/input, which needs the `input` group (X11 only)."
            } else if os == Os::Windows {
                "Touch and hold on a precision touchpad to open the pie, move the finger to a slice, lift to run it. \
                 This reads the touchpad's raw input (registered only while this is on)."
            } else {
                "Touch and hold on the trackpad to open the pie, move the finger to a slice, lift to run it. \
                 This uses an undocumented system interface (loaded only while this is on)."
            },
        );
        toggle_row(
            ui,
            &mut cfg.touch_trigger,
            "Open the pie with a trackpad hold",
            "Uses the hold time above. Off by default: a finger resting on a trackpad is common, and a key combination (Behavior > Keyboard) is an alternative that needs no hold.",
            accent,
        );
        note(ui, &trackpad_status_text(cfg.touch_trigger, status));
        // A scan looks at the system without starting the touch source, so it works while the
        // switch is off. Pressing it is a decision of the person: when it finds a trackpad (a
        // Bluetooth one, a laptop that was docked) it switches the hold on.
        actions(ui, |ui| {
            if button(ui, Look::Soft, Some(symbols::SCAN), "Scan for trackpad").clicked()
                && crate::tap::touch_scan() > 0
            {
                cfg.touch_trigger = true;
            }
        });
        if let Some(text) = scan_text(os, crate::tap::touch_last_scan(), cfg.touch_trigger) {
            note(ui, &text);
        }
        ui.add_enabled_ui(cfg.touch_trigger, |ui| {
            note(ui, extra_finger_hint(os));
            slider_row(
                ui,
                "How still the finger must stay",
                &mut cfg.touch_still_mm,
                0.5..=6.0,
                " mm",
                accent,
            );
            row(
                ui,
                "Extra click",
                "What one more finger does while the pie is open.",
                |ui| {
                    let all = [
                        TouchClickAction::SwitchPie,
                        TouchClickAction::PickHovered,
                        TouchClickAction::Nothing,
                    ];
                    let labels: Vec<&str> = all.iter().map(|&a| touch_click_label(a)).collect();
                    let at = all
                        .iter()
                        .position(|&a| a == cfg.touch_click_action)
                        .unwrap_or(0);
                    if let Some(i) = select(ui, 230.0, touch_click_label(cfg.touch_click_action), &labels, at) {
                        cfg.touch_click_action = all[i];
                    }
                },
            );
            slider_row(
                ui,
                "Ignore holds after typing",
                &mut cfg.touch_typing_guard_ms,
                0..=2000,
                " ms",
                accent,
            );
            toggle_row(
                ui,
                &mut cfg.touch_lock,
                "Lock with three fingers",
                "While the pie is open, tap with two more fingers to lock CursorPie. \
                 A hold then only shows a notice; hold with one finger and tap with two to unlock. \
                 The lock is the same one as Lock with Esc, so it also stops the mouse trigger.",
                accent,
            );
            if os.has_haptics() {
                toggle_row(
                    ui,
                    &mut cfg.haptics,
                    "Haptic feedback",
                    "A tick when the pie opens and when the mode switches. Trackpad only; a mouse is silent.",
                    accent,
                );
                ui.add_enabled_ui(cfg.haptics, |ui| {
                    toggle_row(
                        ui,
                        &mut cfg.haptic_hover,
                        "Tick when the slice changes",
                        "",
                        accent,
                    );
                });
            }
        });
    });
}

/// The note under the trackpad switch: one finger holds, a second one clicks, and which system
/// gesture may take that second finger instead.
fn extra_finger_hint(os: Os) -> &'static str {
    match os {
        Os::Linux => {
            "One finger holds, a second clicks. The system may call that a right-click; CursorPie \
             swallows it while the pie is open."
        }
        Os::Windows => {
            "One finger holds, a second clicks. Windows may call that a right-click; CursorPie \
             swallows it while the pie is open. If a tap and hold clicks the app under the pie, turn \
             off \"Tap twice and drag to multi-select\" in Settings > Bluetooth & devices > Touchpad."
        }
        Os::Mac => {
            "One finger holds, a second clicks. macOS may call that a secondary click; CursorPie \
             swallows it while the pie is open."
        }
    }
}

/// The notice as it will look, in the accent and the material that are set, on a strip of the
/// page color: what "Show what CursorPie does" switches on.
fn hud_preview(ui: &mut egui::Ui, cfg: &Config) {
    use crate::ui::hud::{self, HudKind, HudNote};
    ui.add_space(GAP);
    // the strip grows with the size, so the pill and its shadow always fit
    let height = (hud::scale_of(cfg) * 56.0 + 40.0).max(96.0);
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        egui::Sense::hover(),
    );
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, control_r(), pal().bg);
    // what a slice named "GitHub" that opens a link shows: the name of the slice and what it does
    let link = HudNote::new(HudKind::Link, "Open link", "github.com");
    let note = link.in_slice("", "GitHub");
    hud::paint_pill(&painter, rect.center(), &note, &hud::PillLook::at_rest(cfg));
}

#[cfg(test)]
mod bridge_text_tests {
    use super::*;
    use crate::bridge::Status;

    #[test]
    fn the_status_line_says_what_is_connected_or_missing() {
        let mut st = Status {
            running: true,
            ..Status::default()
        };
        assert!(bridge_status_text(&st).contains("no supported browser"));
        st.registered = vec!["Chrome", "Firefox"];
        assert!(bridge_status_text(&st).contains("Ready for: Chrome, Firefox"));
        st.browsers = vec![("Firefox".into(), 1), ("Chrome".into(), 12)];
        assert_eq!(
            bridge_status_text(&st),
            "Connected: Firefox (1 tab), Chrome (12 tabs)."
        );
        st.playing = 2;
        st.chats = vec![("whatsapp".into(), Some(3)), ("telegram".into(), None)];
        assert_eq!(
            bridge_status_text(&st),
            "Connected: Firefox (1 tab), Chrome (12 tabs). Sound in 2 tabs. WhatsApp: 3 unread. Telegram is open."
        );
        st.outdated = vec!["Chrome".into()];
        assert!(bridge_status_text(&st).contains("extension in Chrome is older than this app"));
        st.playing = 0;
        st.chats.clear();
        st.outdated.clear();
        st.browsers.clear();
        st.errors = vec!["Brave: permission denied".into()];
        assert!(bridge_status_text(&st).contains("permission denied"));
        assert_eq!(
            bridge_status_text(&Status::default()),
            "Not started yet: save the settings to start the link."
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_panel_says_what_the_system_can_do() {
        assert!(
            keyboard_status_text(Os::Linux, true, true)
                .unwrap()
                .contains("Wayland")
        );
        assert!(
            keyboard_status_text(Os::Linux, true, false)
                .unwrap()
                .contains("Wayland")
        );
        assert_eq!(keyboard_status_text(Os::Mac, false, false), None);
        assert!(
            keyboard_status_text(Os::Linux, false, true)
                .unwrap()
                .contains("grabbed")
        );
        assert!(
            keyboard_status_text(Os::Windows, false, true)
                .unwrap()
                .contains("Alt")
        );
        assert!(keyboard_status_text(Os::Mac, false, true).is_some());
    }

    #[test]
    fn the_keyboard_panel_draws_with_and_without_a_combination() {
        use crate::keys::{MOD_CTRL, Shortcut, key};
        let ctx = egui::Context::default();
        crate::ui::fonts::install(&ctx);
        for set in [false, true] {
            let mut cfg = Config::default();
            if set {
                cfg.key_trigger = Some(Shortcut::new(key::SPACE, MOD_CTRL));
            }
            let mut ed = Ed::default();
            ctx.run_ui(Default::default(), |ui| {
                keyboard_panel(ui, &mut cfg, &mut ed, Color32::GRAY);
            })
            .drop_without_applying_deltas();
        }
    }

    #[test]
    fn a_scan_says_what_it_found_in_the_words_of_the_os() {
        assert_eq!(
            scan_text(Os::Mac, None, false),
            None,
            "nothing before the first scan"
        );
        assert_eq!(
            scan_text(Os::Mac, Some(0), false).as_deref(),
            Some("Scan: no trackpad found.")
        );
        assert!(
            scan_text(Os::Windows, Some(0), true)
                .unwrap()
                .contains("precision touchpad")
        );
        assert!(
            scan_text(Os::Linux, Some(1), true)
                .unwrap()
                .contains("1 touchpad found")
        );
        assert!(
            scan_text(Os::Mac, Some(2), true)
                .unwrap()
                .contains("2 trackpads found")
        );
        assert!(
            scan_text(Os::Mac, Some(1), false)
                .unwrap()
                .contains("Turn the switch on")
        );
    }

    #[test]
    fn the_trackpad_panel_draws_in_every_state_and_says_what_is_going_on() {
        use crate::tap::TouchStatus::*;
        let ctx = egui::Context::default();
        crate::ui::fonts::install(&ctx);
        for on in [false, true] {
            for st in [
                Off,
                Unavailable,
                NoDevice,
                NoPermission { devices: 1 },
                Ready {
                    devices: 1,
                    built_in: true,
                },
                Ready {
                    devices: 2,
                    built_in: false,
                },
            ] {
                let mut cfg = Config {
                    touch_trigger: on,
                    ..Config::default()
                };
                ctx.run_ui(Default::default(), |ui| {
                    trackpad_panel(ui, &mut cfg, Color32::GRAY, st);
                })
                .drop_without_applying_deltas();
            }
        }
        assert!(trackpad_status_text_for(Os::Mac, true, Unavailable).contains("not available"));
        assert!(
            trackpad_status_text_for(
                Os::Mac,
                true,
                Ready {
                    devices: 1,
                    built_in: true
                }
            )
            .contains("Built-in")
        );
        assert!(trackpad_status_text_for(Os::Mac, true, NoDevice).contains("No trackpad"));
        assert!(
            trackpad_status_text_for(
                Os::Mac,
                false,
                Ready {
                    devices: 1,
                    built_in: true
                }
            )
            .starts_with("Off")
        );
        // Windows says touchpad things, and has no haptics to talk about
        let win = |on, st| trackpad_status_text_for(Os::Windows, on, st);
        assert!(win(true, Unavailable).contains("Windows"));
        assert!(win(true, NoDevice).contains("precision touchpad"));
        let ready = win(
            true,
            Ready {
                devices: 1,
                built_in: false,
            },
        );
        assert!(ready.starts_with("Precision touchpad") && !ready.contains("Haptics"));
        assert!(win(false, Off).starts_with("Off"));
        // Linux: no haptics sentence, and a missing permission names the fix
        let lin = |on, st| trackpad_status_text_for(Os::Linux, on, st);
        let found = lin(
            true,
            Ready {
                devices: 1,
                built_in: false,
            },
        );
        assert!(found.contains("Touchpad found") && !found.contains("Haptics"));
        let denied = lin(true, NoPermission { devices: 1 });
        assert!(denied.contains("input") && denied.contains("usermod"));
        assert!(lin(false, Off).starts_with("Off"));
        assert!(!extra_finger_hint(Os::Linux).contains("macOS"));
        assert!(extra_finger_hint(Os::Windows).contains("Windows"));
        assert!(extra_finger_hint(Os::Mac).contains("macOS"));
        let labels: Vec<_> = [
            TouchClickAction::SwitchPie,
            TouchClickAction::PickHovered,
            TouchClickAction::Nothing,
        ]
        .map(touch_click_label)
        .to_vec();
        assert!(labels[0] != labels[1] && labels[1] != labels[2]);
    }

    #[test]
    fn every_desktop_choice_has_its_own_label() {
        let labels: Vec<String> = crate::platform::OS
            .desktop_modes()
            .iter()
            .map(|&m| desktop_mode_label(m))
            .collect();
        for (i, a) in labels.iter().enumerate() {
            assert!(!a.is_empty());
            assert!(!labels[..i].contains(a), "{a} is listed twice");
        }
        assert!(desktop_mode_label(DesktopMode::BringToCurrent).contains("experimental"));
    }

    #[test]
    fn the_new_window_hint_names_what_this_os_does() {
        let hint = new_window_hint();
        assert!(!hint.is_empty());
        assert_eq!(
            hint.contains("Cmd+N"),
            crate::platform::OS == crate::platform::Os::Mac
        );
    }
}
