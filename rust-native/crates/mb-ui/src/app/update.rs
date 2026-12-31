use super::*;

impl App {
    pub(super) fn show_update(&mut self) {
        match self.update_phase {
            UpdatePhase::Downloading => {
                self.set_status("正在下载更新，请稍候…");
                return;
            }
            UpdatePhase::Checking => {
                // 静默检查在途时用户主动点更新：把这次结果按手动检查处理，不另开线程抢写槽。
                self.update_manual_requested = true;
                self.set_status("正在检查更新…");
                return;
            }
            UpdatePhase::Idle => {}
        }
        self.start_update_check(true);
    }

    pub(super) fn start_update_check(&mut self, manual: bool) {
        self.update_phase = UpdatePhase::Checking;
        self.update_manual_requested = manual;
        if manual {
            self.set_status("正在检查更新…");
        }
        let slot = Arc::clone(&self.update_slot);
        let hwnd = self.hwnd;
        let url = mb_update::online::manifest_url();
        std::thread::spawn(move || {
            let res =
                mb_update::online::fetch_manifest(&url, mb_update::online::MANIFEST_TIMEOUT_MS);
            if let Ok(mut g) = slot.lock() {
                *g = Some(UpdateResult::Checked(res));
            }
            ui::post_message(hwnd, WM_APP_UPDATE_DONE, 0, 0);
        });
    }

    /// 启动 8s 后的静默检查：失败不打扰；有新版只在状态栏提示。
    pub(super) fn start_silent_update_check(&mut self) {
        if self.update_phase != UpdatePhase::Idle {
            return;
        }
        self.start_update_check(false);
    }

    pub(super) fn on_checked_result(&mut self, result: Result<mb_update::manifest::Manifest, String>) {
        let manual = std::mem::take(&mut self.update_manual_requested);
        if !manual {
            if let Ok(info) = result {
                if mb_update::manifest::is_newer(&info.version, APP_VERSION) {
                    self.set_status(&format!(
                        "发现新版本 v{}，点右上角「更新」即可升级",
                        info.version
                    ));
                }
            }
            return;
        }
        match result {
            Err(e) => {
                self.set_status("检查更新失败");
                msgbox::message_box(
                    self.hwnd,
                    "检查更新失败",
                    &format!(
                        "{e}\n\n可手动下载：\n{}",
                        mb_update::online::RELEASES_URL
                    ),
                    true,
                );
            }
            Ok(info) => self.on_manual_check_ok(info),
        }
    }

    pub(super) fn on_manual_check_ok(&mut self, info: mb_update::manifest::Manifest) {
        if !mb_update::manifest::is_newer(&info.version, APP_VERSION) {
            self.set_status(&format!("已是最新版本 v{APP_VERSION}"));
            msgbox::message_box(
                self.hwnd,
                "检查更新",
                &format!("已是最新版本 v{APP_VERSION}。"),
                false,
            );
            return;
        }
        let prompt = update_prompt(&info);
        if msgbox::confirm(self.hwnd, "发现新版本", &prompt) {
            self.start_update_download(info);
        } else {
            self.set_status("已取消更新");
        }
    }

    pub(super) fn on_download_result(&mut self, result: Result<UpdateReady, String>) {
        self.update_manual_requested = false;
        match result {
            Err(e) => {
                self.set_status("更新失败");
                msgbox::message_box(
                    self.hwnd,
                    "更新失败",
                    &format!(
                        "{e}\n\n可手动下载：\n{}",
                        mb_update::online::RELEASES_URL
                    ),
                    true,
                );
            }
            Ok(ready) => self.launch_update(ready),
        }
    }

    pub(super) fn on_update_result(&mut self) {
        let Some(res) = self.update_slot.lock().ok().and_then(|mut g| g.take()) else {
            return;
        };
        self.update_phase = UpdatePhase::Idle;
        match res {
            UpdateResult::Checked(result) => self.on_checked_result(result),
            UpdateResult::Downloaded(result) => self.on_download_result(result),
        }
    }

    pub(super) fn start_update_download(&mut self, info: mb_update::manifest::Manifest) {
        let exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(e) => {
                self.set_status("更新失败");
                msgbox::message_box(self.hwnd, "更新失败", &format!("获取程序路径失败：{e}"), true);
                return;
            }
        };
        let Some(app_dir) = exe.parent().map(|p| p.to_path_buf()) else {
            self.set_status("更新失败");
            msgbox::message_box(self.hwnd, "更新失败", "无法确定程序所在目录", true);
            return;
        };
        let workdir = match mb_update::online::ensure_update_dir(&app_dir) {
            Ok(w) => w,
            Err(e) => {
                self.set_status("无法在线更新");
                msgbox::message_box(
                    self.hwnd,
                    "无法在线更新",
                    &format!(
                        "{e}\n\n可手动下载：\n{}",
                        mb_update::online::RELEASES_URL
                    ),
                    true,
                );
                return;
            }
        };
        self.update_phase = UpdatePhase::Downloading;
        self.update_manual_requested = false;
        self.set_status(&format!("正在下载更新 v{}…", info.version));
        let slot = Arc::clone(&self.update_slot);
        let hwnd = self.hwnd;
        let version = info.version.clone();
        std::thread::spawn(move || {
            let dest = workdir.join("update.zip");
            let res = (|| -> Result<UpdateReady, String> {
                mb_update::online::download(
                    &info,
                    &dest,
                    mb_update::online::DOWNLOAD_TIMEOUT_MS,
                    None,
                )?;
                let staging = match mb_update::online::prepare_staging(&dest, &workdir) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = std::fs::remove_file(&dest);
                        return Err(e);
                    }
                };
                Ok(UpdateReady { version, staging })
            })();
            if let Ok(mut g) = slot.lock() {
                *g = Some(UpdateResult::Downloaded(res));
            }
            ui::post_message(hwnd, WM_APP_UPDATE_DONE, 0, 0);
        });
    }

    pub(super) fn launch_update(&mut self, ready: UpdateReady) {
        let exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(e) => {
                self.set_status("更新失败");
                msgbox::message_box(
                    self.hwnd,
                    "更新失败",
                    &format!("获取程序路径失败：{e}\n\n可手动下载：\n{}", mb_update::online::RELEASES_URL),
                    true,
                );
                return;
            }
        };
        let Some(app_dir) = exe.parent().map(|p| p.to_path_buf()) else {
            self.set_status("更新失败");
            msgbox::message_box(self.hwnd, "更新失败", "无法确定程序所在目录", true);
            return;
        };
        match mb_update::apply::launch(
            &app_dir,
            &ready.staging,
            std::process::id(),
            &ready.version,
            &exe,
        ) {
            Ok(_) => {
                self.set_status(&format!(
                    "正在更新到 v{}，程序会自动重启…",
                    ready.version
                ));
                let hwnd = self.hwnd;
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(UPDATE_EXIT_DELAY_MS));
                    ui::post_message(hwnd, WM_APP_UPDATE_EXIT, 0, 0);
                });
            }
            Err(e) => {
                self.set_status("更新失败");
                msgbox::message_box(
                    self.hwnd,
                    "更新失败",
                    &format!(
                        "无法启动替换器：{e}\n\n可手动下载：\n{}",
                        mb_update::online::RELEASES_URL
                    ),
                    true,
                );
            }
        }
    }
}

fn update_prompt(info: &mb_update::manifest::Manifest) -> String {
    let notes = info.notes.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut text = format!(
        "当前 v{APP_VERSION} → 最新 v{}（更新包 {}）",
        info.version,
        mb_update::manifest::human_size(info.size)
    );
    if !notes.is_empty() {
        text.push_str("\n\n");
        text.extend(notes.chars().take(300));
    }
    text.push_str("\n\n下载完成后程序会自动关闭、替换文件并重新启动。");
    text
}
