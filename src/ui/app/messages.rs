//! Applies one [`Msg`] (sent by the event tap, the tray menu or a file-picker thread) to the UI state.

use super::App;
use crate::config::flow::{add_flow, import_flow_report};
use crate::config::share::read_bundle;
use crate::config::{
    Action, Flow, Item, ItemKind, MAX_CONFIG_FILE_BYTES, NativeOp, NodeKind, cfg, has_commands,
    item_at_mut, parse_config, profile_has_commands, read_text_capped,
};
use crate::msg::Msg;
use crate::platform;
use crate::ui::appicon;
use crate::ui::settings::Slot;
use eframe::egui;
use std::time::{Duration, Instant};

impl App {
    /// Applies one message. Anything that touches the config edits the Settings *copy* (`self.edit`).
    pub(super) fn handle_msg(&mut self, ctx: &egui::Context, msg: Msg) {
        match msg {
            Msg::ShowPie {
                x,
                y,
                profile,
                path,
            } => {
                // a real gesture takes over from any preview, and from the lock animation
                self.preview_until = None;
                self.lock_anim = None;
                self.lock_over_pie = false;
                diag::log!(
                    "ui",
                    "msg_show_pie",
                    x = x,
                    y = y,
                    profile = profile,
                    depth = path.len()
                );
                // A pie that opens because the lock was opened while the trigger is still held
                // comes at once, with the padlock opening in its middle: it does not wait for the
                // "locked" pill that is on screen (that pill is the reason the person unlocks).
                let from_unlock = path.is_empty() && crate::tap::touch::lock::take_reveal();
                if !from_unlock && self.defer_pie_for_hud(ctx, x, y, profile, &path) {
                    return;
                }
                self.lock_reveal = from_unlock.then(Instant::now);
                self.show_pie(ctx, x, y, profile, path);
            }
            Msg::PieBlocked { x, y, touch } => self.pie_blocked(ctx, x, y, touch),
            Msg::OpenSettings { x, y, about } => {
                // every Msg::OpenSettings comes from the pie (Space or the hold): no update sheet over it
                if !self.settings_open {
                    self.settings_from_pie = true;
                }
                self.open_settings(ctx, egui::pos2(x as f32, y as f32), about);
            }
            Msg::UpdateOutcome { x, y, outcome } => {
                self.open_settings(ctx, egui::pos2(x as f32, y as f32), true);
                self.ed.update_offer = None;
                self.ed.update_done = Some(outcome);
                // Settings is open now, which turns the pie off: make sure it is in front, so a
                // window that opened by itself (a login start) is never left hidden behind others
                self.raise_settings(ctx, "update_outcome");
            }
            Msg::OpenWelcome { x, y } => self.open_welcome(ctx, egui::pos2(x as f32, y as f32)),
            Msg::Hover(h) => {
                if h.is_some()
                    && h != self.hover
                    && self.last_tick.elapsed() > Duration::from_millis(60)
                    && cfg().sound
                {
                    platform::tick();
                    self.last_tick = Instant::now();
                }
                self.hover = h;
            }
            Msg::LockAnim { x, y, locked } => self.lock_anim_start(ctx, x, y, locked),
            Msg::Hud(note) => self.hud_note(ctx, note),
            Msg::HudEnd => self.hud_end(ctx),
            Msg::Panel(req) => self.panel_request(ctx, req),
            Msg::PanelPatch {
                panel,
                patch,
                source,
            } => self.panel_patch(ctx, &panel, &patch, &source),
            Msg::PanelClose { panel, source } => self.panel_close(ctx, &panel, &source),
            Msg::Haptic(kind) => {
                platform::haptic(kind);
            }
            Msg::NewProfileAppPicked(bundle) => self.ed.new_profile_app = bundle,
            Msg::InstalledApps(apps) => {
                // a read that ends after Settings was closed would put the list back for good
                if self.settings_open {
                    self.ed.installed = apps;
                    self.ed.installed_scan = crate::ui::settings::AppScan::Done;
                }
            }
            Msg::ProfileImportPicked(file) => self.import_profile(&file),
            Msg::FlowImportPicked(file) => self.import_flow(&file),
            Msg::FlowHubInstall { flow, reply } => self.flow_hub_install(*flow, &reply),
            Msg::Notice(text) => self.say(text),
            Msg::SmartDone { forget, lines } => self.smart_done(forget, lines),
            Msg::CpdDone { installed, result } => self.cpd_done(installed, result),
            Msg::ExportFailed { what, reason } => self.export_failed(&what, reason),
            Msg::FlowKit(status) => {
                self.say(status.notice());
                self.ed.flow_kit = status;
            }
            Msg::FlowRan { id, report } => self.flow_ran(id, report),
            Msg::UpdateChecked { manual, result } => self.update_checked(manual, result),
            Msg::UpdateStaged(result) => self.update_staged(ctx, result),
            Msg::MouseChanged { new, name, extra } => {
                let which = if new { "New mouse" } else { "Mouse back again" };
                self.say(format!("{which}: {name} ({extra} extra buttons)"));
            }
            Msg::ButtonScanned(button) => {
                if let Some(scan) = self.ed.scan.as_mut() {
                    scan.press(button);
                }
            }
            Msg::Warm { general, app } => {
                self.warm(ctx, general, app);
                // the pie may open in `pie_hold_ms`: have the window mapped by then
                let hold = std::time::Duration::from_millis(cfg().pie_hold_ms);
                self.enter_standby(ctx, hold + super::standby::STANDBY_EXTRA, false);
            }
            Msg::Refocus => {
                // The chooser is gone and the system hands the focus back by itself, often to the
                // window that was below Settings. Raise only if Settings really does not have it:
                // a raise on top of a window that has the focus makes it flicker or lose its place.
                // (The picker sends this twice, so a handover that comes late is caught too.)
                let focused = ctx.input(|i| i.viewport().focused).unwrap_or(false);
                if self.settings_open && !focused {
                    self.raise_settings(ctx, "chooser_closed");
                }
                // While the chooser was open the compositor stopped asking Settings for frames
                // (it was covered or unfocused), so what is on screen can be a stale buffer. Draw
                // on a timer for a moment so the first real frames replace it.
                if self.settings_open {
                    self.start_repaint_burst(ctx);
                }
            }
            Msg::HidePie => {
                diag::log!(
                    "ui",
                    "hide_pie",
                    was_open = self.pie_open,
                    was_visible = self.visible
                );
                crate::ui::memlog::mark("hide_pie");
                self.hover = None;
                // a pie that still waited for the notice to leave is not wanted any more
                self.pie_pending = None;
                self.lock_reveal = None;
                self.pie_open = false;
                self.preview_until = None;
                // the pie that took the pointer for a trackpad hold lets it through again while it
                // fades; Settings shares this window and must keep its clicks (see
                // `passthrough_after_hide`)
                ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(
                    super::windows::passthrough_after_hide(self.settings_open),
                ));
            }
            Msg::KeyCaptured(sc)
                if self
                    .ed
                    .recording
                    .as_ref()
                    .is_some_and(|r| matches!(r.slot, Slot::KeyPie | Slot::KeyPieApp)) =>
            {
                // a combination of the keyboard trigger (Behavior > Input > Keyboard)
                let slot = self.ed.recording.take().map(|r| r.slot);
                self.ed.stop_recording();
                if let Some(w) = self.welcome.as_mut() {
                    // the welcome guide asks for the combination on its own page
                    let kept = if slot == Some(Slot::KeyPieApp) {
                        w.set_app_key(sc)
                    } else {
                        w.set_key(sc)
                    };
                    if !kept {
                        // not a usable one (no modifier, or the other pie's): say so and listen again
                        self.ed.rearm_key_trigger_rec(slot.unwrap_or(Slot::KeyPie));
                    }
                } else {
                    self.edit.set_key_trigger(slot == Some(Slot::KeyPieApp), sc);
                }
            }
            Msg::KeyCaptured(sc) => {
                // a shortcut block of the Flow tab, or a field of a slice of the Menu tab
                let flow_block = self.ed.recording.as_ref().and_then(|r| match r.slot {
                    Slot::Node(id) => Some((r.profile, id)),
                    _ => None,
                });
                if let Some((flow, id)) = flow_block {
                    self.ed.recording = None;
                    if let Some(f) = self.edit.flows.get_mut(flow)
                        && let Some(n) = f.node_mut(id)
                        && let NodeKind::Key(k) = &mut n.kind
                    {
                        *k = sc;
                    }
                } else if let Some(rec) = self.ed.recording.take()
                    && let Some(p) = self.edit.profiles.get_mut(rec.profile)
                    && let Some(item) = item_at_mut(&mut p.items, &rec.path)
                {
                    match (&mut item.kind, rec.slot) {
                        (ItemKind::Mode { back, .. }, Slot::Back) => *back = Action::Key(sc),
                        (ItemKind::Mode { forward, .. }, Slot::Forward) => {
                            *forward = Action::Key(sc)
                        }
                        (ItemKind::Mode { extra, .. }, Slot::Extra(b)) => {
                            extra.insert(b, Action::Key(sc));
                        }
                        (ItemKind::Run(a), Slot::Run) => *a = Action::Key(sc),
                        _ => {}
                    }
                }
            }
            Msg::RecordCancelled => self.ed.recording = None,
            Msg::IconPicked {
                profile,
                path,
                file,
                note,
            } => {
                if let Some(p) = self.edit.profiles.get_mut(profile)
                    && let Some(item) = item_at_mut(&mut p.items, &path)
                {
                    item.icon = file;
                }
                // a copy may have been made in the icons folder: "Mine" lists it at once
                self.ed.reload_user_icons();
                if let Some(note) = note {
                    self.say(note);
                }
            }
            Msg::IconDeleted { file, error } => {
                self.ed.icons.revalidate();
                self.ed.reload_user_icons();
                let name = file_label(&file);
                match error {
                    Some(why) => self.say(why),
                    None => {
                        let used: usize = self
                            .edit
                            .profiles
                            .iter()
                            .map(|p| count_icon(&p.items, &file))
                            .sum();
                        self.say(match used {
                            0 => format!("Deleted {name}."),
                            1 => format!("Deleted {name}. One slice used it and now shows ?."),
                            n => format!("Deleted {name}. {n} slices used it and now show ?."),
                        });
                    }
                }
            }
            Msg::IconRefused { file, lines } => {
                if let Some(first) = lines.first() {
                    self.say(first.clone());
                }
                self.import_report = Some(super::ImportSheet {
                    file: file_label(&file),
                    imported: false,
                    lines,
                });
            }
            Msg::AppPicked { profile, bundle } => {
                if let Some(i) = self.edit.profile_owning(&bundle, Some(profile)) {
                    let name = self.edit.profiles[i].name.clone();
                    self.say(format!(
                        "That app already has the profile \u{201c}{name}\u{201d}. An app can have only one."
                    ));
                } else if let Some(p) = self.edit.profiles.get_mut(profile)
                    && !p.apps.contains(&bundle)
                {
                    p.apps.push(bundle);
                }
            }
            // streamed with a size cap: a wrong file is never read whole into memory
            Msg::ImportPicked(file) => match read_text_capped(&file, MAX_CONFIG_FILE_BYTES)
                .and_then(|t| parse_config(&t))
            {
                Some(cfg_in) => {
                    let warn = has_commands(&cfg_in);
                    diag::log!(
                        "ui",
                        "import_config",
                        ok = true,
                        profiles = cfg_in.profiles.len(),
                        has_commands = warn
                    );
                    self.edit = cfg_in;
                    self.ed.profile = 0;
                    self.ed.reset_nav();
                    self.ed.stop_recording();
                    self.ed.icons.revalidate();
                    self.say(if warn {
                        "Imported. This config can run shell commands, write files or send messages - review them before you Save."
                    } else {
                        "Imported. Review it, then press Save to apply."
                    });
                }
                None => {
                    diag::log!("ui", "import_config", ok = false);
                    self.say("That file is not a valid CursorPie config.")
                }
            },
            Msg::Tray(id) => self.handle_tray(ctx, &id),
            Msg::FlowAppPicked { flow, node, app } => {
                if let Some(n) = self
                    .edit
                    .flows
                    .get_mut(flow)
                    .and_then(|f| f.nodes.iter_mut().find(|n| n.id == node))
                {
                    match &mut n.kind {
                        NodeKind::OpenApp(_) => n.kind = NodeKind::OpenApp(app),
                        // *Open app (smart)* keeps its way of opening; only the app changes
                        NodeKind::Native {
                            op: NativeOp::OpenAppSmart,
                            a,
                            ..
                        } => *a = app,
                        _ => {}
                    }
                }
            }
            Msg::ActionUrlPicked {
                profile,
                path,
                slot,
                url,
            } => {
                if let Some(p) = self.edit.profiles.get_mut(profile)
                    && let Some(item) = item_at_mut(&mut p.items, &path)
                {
                    match (&mut item.kind, slot) {
                        (ItemKind::Mode { extra, .. }, Slot::Extra(b)) => {
                            extra.insert(b, Action::OpenUrl(url));
                        }
                        (ItemKind::Run(a), Slot::Run) => *a = Action::OpenUrl(url),
                        (ItemKind::Mode { back, .. }, Slot::Back) => *back = Action::OpenUrl(url),
                        (ItemKind::Mode { forward, .. }, Slot::Forward) => {
                            *forward = Action::OpenUrl(url)
                        }
                        _ => {}
                    }
                }
            }
            Msg::SmartPinPicked {
                profile,
                path,
                name,
                target,
                site,
            } => {
                // an app wears its own icon; a site is left empty, so the icon that was fetched
                // for it is used
                let icon = if site {
                    String::new()
                } else {
                    appicon::app_id_for_action(&target, &self.ed.installed)
                        .map(|id| appicon::slice_icon_string(appicon::SliceTone::Color, &id))
                        .unwrap_or_else(|| "ico:app-window".to_string())
                };
                if let Some(p) = self.edit.profiles.get_mut(profile)
                    && let Some(item) = item_at_mut(&mut p.items, &path)
                    && let ItemKind::Smart(s) = &mut item.kind
                    && s.pinned.len() < crate::config::MAX_ITEMS
                    && !s
                        .pinned
                        .iter()
                        .any(|x| x.site == site && x.target == target)
                {
                    s.pinned.push(crate::config::SmartPin {
                        name,
                        icon,
                        target,
                        site,
                    });
                }
            }
            Msg::ActionAppPicked {
                profile,
                path,
                slot,
                app,
            } => {
                // the icon of the picked app, for a slice that already shows an app's icon or
                // still has the icon a new "Open app" slice starts with
                let app_id = appicon::app_id_for_action(&app, &self.ed.installed);
                if let Some(p) = self.edit.profiles.get_mut(profile)
                    && let Some(item) = item_at_mut(&mut p.items, &path)
                {
                    match (&mut item.kind, slot) {
                        (ItemKind::Mode { extra, .. }, Slot::Extra(b)) => {
                            extra.insert(b, Action::OpenApp(app));
                        }
                        (ItemKind::Run(a), Slot::Run) => {
                            *a = Action::OpenApp(app);
                            let tone = match appicon::parse_slice(&item.icon) {
                                Some((tone, _)) => Some(tone),
                                None if appicon::is_placeholder_icon(&item.icon) => {
                                    Some(appicon::SliceTone::Color)
                                }
                                None => None,
                            };
                            if let (Some(tone), Some(id)) = (tone, app_id) {
                                item.icon = appicon::slice_icon_string(tone, &id);
                            }
                        }
                        (ItemKind::Mode { back, .. }, Slot::Back) => *back = Action::OpenApp(app),
                        (ItemKind::Mode { forward, .. }, Slot::Forward) => {
                            *forward = Action::OpenApp(app)
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

impl App {
    /// Opens the profile in `file` in the import tray: it is shown beside the pie being edited and
    /// nothing is added until slices are dragged across (or the tray adds all of it as a new
    /// pie). Nothing is written to the icons folder yet.
    fn import_profile(&mut self, file: &str) {
        if !self.settings_open {
            return; // the chooser answered after Settings was closed
        }
        match read_bundle(file) {
            Ok(bundle) => {
                let runs_commands = profile_has_commands(&bundle.profile)
                    || bundle.flows().iter().any(Flow::has_commands);
                self.ed.stop_recording();
                self.ed.open_import(bundle, file_label(file), runs_commands);
                self.say(if runs_commands {
                    "Pie opened beside yours. Some of its slices can run shell commands, write files or send messages: they are marked. Drag the slices you need across, pick several with select mode, or add it all with one button."
                } else {
                    "Pie opened beside yours. Drag slices across, pick several with select mode, or add it all with one button; then press Save to apply."
                });
            }
            Err(e) => self.import_refused(file, e),
        }
    }

    /// Shows the sheet that says why a file was refused.
    fn import_refused(&mut self, file: &str, why: String) {
        self.say(why.clone());
        self.import_report = Some(super::ImportSheet {
            file: file_label(file),
            imported: false,
            lines: vec![why],
        });
    }

    /// Adds the flow in `file` to the Settings copy as a new flow. A refused file, or one that had
    /// to be repaired or looks wrong, opens the import sheet that says why.
    fn import_flow(&mut self, file: &str) {
        if !self.settings_open {
            return; // the chooser answered after Settings was closed
        }
        let report = match import_flow_report(file) {
            Ok(r) => r,
            Err(e) => return self.import_refused(file, e),
        };
        let notes = report.notes;
        let runs_commands = report.flow.has_commands();
        match add_flow(&mut self.edit.flows, report.flow) {
            Ok(index) => {
                self.ed.flow = index;
                self.ed.flow_sel = None;
                self.ed.flow_wire = None;
                self.ed.flow_pan = egui::Vec2::ZERO;
                self.ed.stop_recording();
                self.say(if runs_commands {
                    "Flow imported. It can run shell commands, write files or send messages - review them before you Save."
                } else {
                    "Flow imported. Review it, then press Save to apply."
                });
                if !notes.is_empty() {
                    self.import_report = Some(super::ImportSheet {
                        file: file_label(file),
                        imported: true,
                        lines: notes,
                    });
                }
            }
            Err(e) => self.import_refused(file, e),
        }
    }
}

impl App {
    /// The person confirmed a flow of the website's Flow Hub (see [`flowhub`](crate::flowhub)): it is
    /// added as a **new** flow, like an import, and the answer goes back to the thread that waits.
    ///
    /// Normally Settings is closed (a panel is not shown while it is open), so the flow goes straight
    /// into the live config and to disk. When Settings was opened after the question, the flow goes
    /// into the Settings copy instead, where it waits for **Save** like any import: writing the live
    /// config now would be undone by the next Save of that copy.
    fn flow_hub_install(
        &mut self,
        flow: Flow,
        reply: &std::sync::mpsc::Sender<crate::flowhub::Answer>,
    ) {
        use crate::flowhub::Answer;
        let answer = if self.settings_open {
            match add_flow(&mut self.edit.flows, flow) {
                Ok(index) => {
                    let name = self.edit.flows[index].name.clone();
                    self.ed.flow = index;
                    self.ed.flow_sel = None;
                    self.ed.flow_wire = None;
                    self.ed.flow_pan = egui::Vec2::ZERO;
                    self.say(format!(
                        "Flow \"{name}\" added from Flow Hub. Press Save to keep it."
                    ));
                    Answer::InSettings(name)
                }
                Err(e) => Answer::Failed(e),
            }
        } else {
            let added = {
                let mut c = cfg();
                add_flow(&mut c.flows, flow).map(|index| (c.flows[index].name.clone(), c.clone()))
            };
            match added {
                Ok((name, snapshot)) => {
                    crate::config::save_config_with_backup(&snapshot);
                    Answer::Installed(name)
                }
                Err(e) => Answer::Failed(e),
            }
        };
        let _ = reply.send(answer);
    }
}

/// The last part of a path, for the sheet.
fn file_label(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

impl App {
    /// A flow was run: the blocks that could not do their work are marked in the Flow tab (until
    /// it runs well again), and while Settings is open the details come up in a sheet.
    fn flow_ran(&mut self, id: String, report: Option<crate::flowrun::Report>) {
        match report {
            Some(r) => {
                self.ed.flow_marks.insert(id, r.marks.clone());
                if self.settings_open {
                    self.say(format!("Flow \"{}\": {}", r.flow, r.title));
                    self.run_report = Some(r);
                }
            }
            None => {
                self.ed.flow_marks.remove(&id);
            }
        }
    }
}

/// How many slices, submenus included, have `icon` as their icon.
fn count_icon(items: &[Item], icon: &str) -> usize {
    items
        .iter()
        .map(|it| {
            usize::from(it.icon == icon)
                + match &it.kind {
                    ItemKind::Submenu(children) => count_icon(children, icon),
                    _ => 0,
                }
        })
        .sum()
}
