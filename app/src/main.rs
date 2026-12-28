// SPDX-License-Identifier: MIT
//! LBF Rename — bulk rename with a rule pipeline, live preview, conflict checks and undo.
#![windows_subsystem = "windows"]

mod apply;
mod gui;
mod rules;

use lbf_core::{AppPaths, CommonSettings, ToolInfo, settings as cfg, single_instance};

pub const TOOL: ToolInfo = ToolInfo { id: "rename", name: "LBF Rename", version: env!("CARGO_PKG_VERSION") };
pub const WINDOW_CLASS: &str = "LBF.Rename.Main";
const FTL: &[(&str, &str)] = &[("en", include_str!("../i18n/en/lbfrename.ftl")), ("fa", include_str!("../i18n/fa/lbfrename.ftl"))];

fn main() {
    let args: Vec<String> =
        std::env::args().skip(1).map(|a| if a.starts_with("--") { a } else { std::path::absolute(&a).map(|p| p.display().to_string()).unwrap_or(a) }).collect();
    let paths = AppPaths::new(TOOL.id);
    let mut common: CommonSettings = cfg::load(&paths.common_file);
    if let Ok(l) = std::env::var("LBF_LANG") {
        common.language = Some(l);
    }
    match std::env::var("LBF_THEME").as_deref() {
        Ok("dark") => common.theme = lbf_core::ThemePref::Dark,
        Ok("light") => common.theme = lbf_core::ThemePref::Light,
        _ => {}
    }
    lbf_i18n::init(FTL, common.language.as_deref());
    lbf_core::crash::install(TOOL, &paths);
    // Explorer starts one process per selected item: forward them to the first window.
    let instance = single_instance::SingleInstance::acquire(TOOL.id);
    if !instance.is_primary() {
        single_instance::forward_to_primary(WINDOW_CLASS, &args);
        return;
    }
    let _com = lbf_win::com::ComGuard::sta();
    lbf_ui::init(common.theme);
    gui::run(paths, args);
}
