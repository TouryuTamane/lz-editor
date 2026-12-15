use std::sync::mpsc::{self, Receiver, Sender};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    Toggle,
    NewBuffer,
    ForceQuit,
}

/// Convert RGBA pixels (from `crate::icon::build_app_icon`) to ARGB32 network byte order
/// required by the freedesktop StatusNotifierItem (`ksni::Icon`) specification.
pub fn rgba_to_argb(mut rgba: Vec<u8>) -> Vec<u8> {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1);
    }
    rgba
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use super::*;
    use ksni::blocking::{Handle, TrayMethods};
    use std::sync::LazyLock;

    pub(super) struct LzTray {
        tx: Sender<TrayCommand>,
        wake_tx: Sender<()>,
    }

    impl LzTray {
        pub(super) fn new(tx: Sender<TrayCommand>, wake_tx: Sender<()>) -> Self {
            Self { tx, wake_tx }
        }

        fn send(&self, cmd: TrayCommand) {
            if self.tx.send(cmd).is_ok() {
                let _ = self.wake_tx.send(());
            }
        }
    }

    impl ksni::Tray for LzTray {
        fn id(&self) -> String {
            "lz-editor".to_string()
        }

        fn title(&self) -> String {
            "LZ Editor".to_string()
        }

        fn icon_name(&self) -> String {
            // Leave IconName empty so GNOME AppIndicator (`appindicatorsupport`) uses
            // `icon_pixmap()` directly instead of unconditionally creating a `Gio.ThemedIcon`
            // that never falls back to `IconPixmap` when the icon is missing from the active theme.
            String::new()
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            static ICON: LazyLock<ksni::Icon> = LazyLock::new(|| {
                let icon = crate::icon::build_app_icon();
                let data = rgba_to_argb(icon.rgba);
                ksni::Icon {
                    width: icon.width as i32,
                    height: icon.height as i32,
                    data,
                }
            });
            vec![ICON.clone()]
        }

        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip {
                title: "LZ Editor [常駐]".to_string(),
                description: "クリックで表示 / 非表示切替".to_string(),
                ..Default::default()
            }
        }

        fn watcher_offline(&self, reason: ksni::OfflineReason) -> bool {
            eprintln!(
                "lz: warning: StatusNotifierWatcher offline ({reason:?}); waiting for tray host"
            );
            true
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            self.send(TrayCommand::Toggle);
        }

        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            use ksni::menu::*;
            vec![
                StandardItem {
                    label: "表示 / 非表示切替 (Toggle)".to_string(),
                    activate: Box::new(|this: &mut Self| {
                        this.send(TrayCommand::Toggle);
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "新規ファイルを開く".to_string(),
                    icon_name: "document-new".to_string(),
                    activate: Box::new(|this: &mut Self| {
                        this.send(TrayCommand::NewBuffer);
                    }),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                StandardItem {
                    label: "完全終了 (Exit)".to_string(),
                    icon_name: "application-exit".to_string(),
                    activate: Box::new(|this: &mut Self| {
                        this.send(TrayCommand::ForceQuit);
                    }),
                    ..Default::default()
                }
                .into(),
            ]
        }
    }

    pub struct TrayHandle {
        rx: Receiver<TrayCommand>,
        handle: Handle<LzTray>,
    }

    impl TrayHandle {
        pub fn spawn(wake_tx: Sender<()>) -> Result<Self, String> {
            let (tx, rx) = mpsc::channel();
            let tray = LzTray::new(tx, wake_tx);
            let handle = tray
                .assume_sni_available(true)
                .spawn()
                .map_err(|e| format!("{e}"))?;
            Ok(Self { rx, handle })
        }

        pub fn try_recv(&self) -> Option<TrayCommand> {
            self.rx.try_recv().ok()
        }

        /// Explicitly shut down the ksni D-Bus StatusNotifierItem service and wait until
        /// the item is unregistered from the session bus.
        pub fn shutdown(&mut self) {
            if !self.handle.is_closed() {
                self.handle.shutdown().wait();
            }
        }
    }

    impl Drop for TrayHandle {
        fn drop(&mut self) {
            self.shutdown();
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod fallback_impl {
    use super::*;

    pub struct TrayHandle {
        _rx: Receiver<TrayCommand>,
    }

    impl TrayHandle {
        pub fn spawn(_wake_tx: Sender<()>) -> Result<Self, String> {
            let (_tx, rx) = mpsc::channel();
            Ok(Self { _rx: rx })
        }

        pub fn try_recv(&self) -> Option<TrayCommand> {
            None
        }

        pub fn shutdown(&mut self) {}
    }
}

#[cfg(target_os = "linux")]
pub use linux_impl::TrayHandle;

#[cfg(not(target_os = "linux"))]
pub use fallback_impl::TrayHandle;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rgba_to_argb_conversion() {
        let rgba = vec![
            0x11, 0x22, 0x33, 0xFF, // pixel 1: R=11, G=22, B=33, A=FF
            0xAA, 0xBB, 0xCC, 0x80, // pixel 2: R=AA, G=BB, B=CC, A=80
        ];
        let argb = rgba_to_argb(rgba);
        assert_eq!(
            argb,
            vec![
                0xFF, 0x11, 0x22, 0x33, // A=FF, R=11, G=22, B=33
                0x80, 0xAA, 0xBB, 0xCC, // A=80, R=AA, G=BB, B=CC
            ]
        );
    }

    #[test]
    fn test_app_icon_converts_cleanly_for_tray_pixmap() {
        let icon = crate::icon::build_app_icon();
        let expected_len = (icon.width * icon.height * 4) as usize;
        assert_eq!(icon.rgba.len(), expected_len);
        let argb = rgba_to_argb(icon.rgba);
        assert_eq!(argb.len(), expected_len);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn test_linux_tray_uses_pixmap_with_empty_icon_name() {
        use ksni::Tray;

        let (tx, _rx) = mpsc::channel();
        let (wake_tx, _wake_rx) = mpsc::channel();
        let tray = linux_impl::LzTray::new(tx, wake_tx);
        assert!(
            tray.icon_name().is_empty(),
            "IconName must be empty so GNOME AppIndicator renders IconPixmap directly"
        );
        let pixmaps = tray.icon_pixmap();
        assert_eq!(pixmaps.len(), 1);
        assert_eq!(pixmaps[0].width, 64);
        assert_eq!(pixmaps[0].height, 64);
        assert_eq!(pixmaps[0].data.len(), 64 * 64 * 4);
    }
}
