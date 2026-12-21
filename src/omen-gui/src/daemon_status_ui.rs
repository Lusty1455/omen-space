//! One offline prompt per window; recovery dismisses the stale prompt.
use crate::daemon_client::{self, DaemonStatus};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use std::cell::RefCell;
use std::rc::Rc;

fn systemd_recovery_args(enabled_state: &str, is_active: bool) -> &'static [&'static str] {
    if enabled_state.trim() == "disabled" && !is_active {
        &["enable", "--now", "omen-space-daemon"]
    } else {
        &["restart", "omen-space-daemon"]
    }
}

async fn resolve_systemd_recovery_args() -> &'static [&'static str] {
    let enabled_state = tokio::process::Command::new("systemctl")
        .args(["is-enabled", "omen-space-daemon"])
        .output()
        .await
        .ok()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default();

    let is_active = tokio::process::Command::new("systemctl")
        .args(["is-active", "--quiet", "omen-space-daemon"])
        .status()
        .await
        .is_ok_and(|s| s.success());

    systemd_recovery_args(&enabled_state, is_active)
}

pub fn bind(window: &gtk::ApplicationWindow) {
    let window = window.downgrade();
    let pending: Rc<RefCell<Option<adw::MessageDialog>>> = Rc::new(RefCell::new(None));
    daemon_client::subscribe_daemon_status(move |status| {
        if status == DaemonStatus::Online {
            // Release the borrow before close(), which can emit a response.
            let dialog = pending.borrow_mut().take();
            if let Some(dialog) = dialog {
                dialog.close();
            }
            return;
        }
        if pending.borrow().is_some() {
            return;
        }
        let Some(window) = window.upgrade() else {
            return;
        };
        let dialog = adw::MessageDialog::new(
            Some(&window),
            Some(crate::i18n::t("daemon_offline_title")),
            Some(crate::i18n::t("daemon_offline_msg")),
        );
        dialog.add_response("cancel", crate::i18n::t("btn_cancel"));
        dialog.add_response("restart", crate::i18n::t("btn_restart"));
        dialog.set_response_appearance("restart", adw::ResponseAppearance::Suggested);
        let state = Rc::downgrade(&pending);
        dialog.connect_response(None, move |dialog, response| {
            if let Some(state) = state.upgrade() {
                state.borrow_mut().take();
            }
            if response == "restart" {
                // Waiting for authentication and init system must not block GTK (#361).
                daemon_client::get_runtime().spawn(async {
                    let is_systemd = std::path::Path::new("/run/systemd/system").exists();
                    if is_systemd {
                        let args = resolve_systemd_recovery_args().await;
                        if tokio::process::Command::new("pkexec")
                            .arg("systemctl")
                            .args(args)
                            .status()
                            .await
                            .is_err()
                        {
                            let _ = tokio::process::Command::new("systemctl")
                                .args(args)
                                .status()
                                .await;
                        }
                    } else if tokio::process::Command::new("pkexec")
                        .args(["rc-service", "omen-space-daemon", "restart"])
                        .status()
                        .await
                        .is_err()
                    {
                        let _ = tokio::process::Command::new("rc-service")
                            .args(["omen-space-daemon", "restart"])
                            .status()
                            .await;
                    }
                });
            }
            dialog.close();
        });
        *pending.borrow_mut() = Some(dialog.clone());
        dialog.present();
    });
}

#[cfg(test)]
mod tests {
    use super::systemd_recovery_args;

    #[test]
    fn enables_and_starts_when_disabled_and_inactive() {
        assert_eq!(
            systemd_recovery_args("disabled\n", false),
            &["enable", "--now", "omen-space-daemon"]
        );
    }

    #[test]
    fn restarts_when_disabled_but_active() {
        assert_eq!(
            systemd_recovery_args("disabled\n", true),
            &["restart", "omen-space-daemon"]
        );
    }

    #[test]
    fn restarts_when_already_enabled() {
        assert_eq!(
            systemd_recovery_args("enabled\n", false),
            &["restart", "omen-space-daemon"]
        );
    }

    #[test]
    fn restarts_when_masked() {
        assert_eq!(
            systemd_recovery_args("masked\n", false),
            &["restart", "omen-space-daemon"]
        );
    }

    #[test]
    fn restarts_when_state_unknown() {
        assert_eq!(
            systemd_recovery_args("", false),
            &["restart", "omen-space-daemon"]
        );
    }
}
