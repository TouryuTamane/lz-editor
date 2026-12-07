use eframe::egui;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    Toggle,
    NewBuffer,
    ForceQuit,
}

/// Convert RGBA pixels (from `crate::icon::build_app_icon`) to ARGB32 network byte order
/// required by the freedesktop StatusNotifierItem (`ksni::Icon`) specification.
pub fn rgba_to_argb(mut rgba: Vec<u8>) -> Vec<u8> {
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.rotate_right(1);
    }
    rgba
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use super::*;
    use ksni::blocking::{Handle, TrayMethods};
    use std::sync::LazyLock;

    struct LzTray {
        tx: Sender<TrayCommand>,
        egui_ctx: Arc<Mutex<Option<egui::Context>>>,
    }

    impl LzTray {
        fn send(&self, cmd: TrayCommand) {
            if self.tx.send(cmd).is_ok() {
                if let Ok(guard) = self.egui_ctx.lock() {
                    if let Some(ctx) = guard.as_ref() {
                        ctx.request_repaint();
                    }
                }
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
            "lz-editor".to_string()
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
        pub fn spawn(egui_ctx: Arc<Mutex<Option<egui::Context>>>) -> Result<Self, String> {
            let (tx, rx) = mpsc::channel();
            let tray = LzTray { tx, egui_ctx };
            let handle = tray.spawn().map_err(|e| format!("{e}"))?;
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
        pub fn spawn(_egui_ctx: Arc<Mutex<Option<egui::Context>>>) -> Result<Self, String> {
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
}
