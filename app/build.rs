fn main() {
    lbf_build::Resources {
        product: "LBF Rename",
        description: "LBF Rename — bulk rename with live preview and undo",
        icon: Some("res/app.ico"),
        manifest: true,
    }
    .compile();
}
