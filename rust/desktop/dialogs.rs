use super::*;

pub(super) fn dialog(ctx: &Context, id: &str, width: f32, add: impl FnOnce(&mut Ui)) {
    let frame = theme::themed_card_frame(ctx).inner_margin(Margin::same(24));
    egui::Window::new(id)
        .id(Id::new(id))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(width);
            add(ui);
        });
}

/// Gives a child UI a fixed width so a combo box truncates instead of widening.
pub(super) fn fixed_width<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.set_min_width(width);
        ui.set_max_width(width);
        add(ui)
    })
    .inner
}

fn resolve_for_compare(path: &Path) -> PathBuf {
    if let Ok(resolved) = std::fs::canonicalize(path) {
        return resolved;
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .and_then(|parent| std::fs::canonicalize(parent).ok());
    match (parent, path.file_name()) {
        (Some(parent), Some(name)) => parent.join(name),
        _ => path.to_path_buf(),
    }
}

/// True when `path` may receive a plaintext export: never the vault itself or
/// a file inside its `kitten-backups` folder.
pub(super) fn export_target_allowed(path: &Path, vault_path: &Path) -> bool {
    let normalize = |value: &Path| -> String {
        let text = value.to_string_lossy();
        if cfg!(windows) {
            text.to_lowercase()
        } else {
            text.into_owned()
        }
    };
    let target = normalize(&resolve_for_compare(path));
    if target == normalize(&resolve_for_compare(vault_path)) {
        return false;
    }
    if let Some(parent) = vault_path.parent() {
        let backups = normalize(&parent.join("kitten-backups"));
        if target.starts_with(&backups) {
            return false;
        }
    }
    true
}

/// Writes exports through a synced temporary file and atomically replaces the target.
pub(super) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    staged.persist(path).map_err(|error| error.error)?;
    Ok(())
}

pub(super) fn save_dialog(name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_file_name(name)
        .add_filter("Coffre Kitten", &["pmvault"])
        .save_file()
}

pub(super) fn input(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    secret: bool,
    width: f32,
) -> Response {
    let palette = theme::palette_of(ui.ctx());
    Frame::new()
        .fill(palette.canvas)
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(value)
                    .frame(false)
                    .password(secret)
                    .hint_text(RichText::new(hint).color(palette.dim))
                    .text_color(palette.text)
                    .desired_width(width),
            )
        })
        .inner
}

pub(super) fn input_multiline(
    ui: &mut Ui,
    value: &mut String,
    width: f32,
    rows: usize,
) -> Response {
    let palette = theme::palette_of(ui.ctx());
    Frame::new()
        .fill(palette.canvas)
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.add(
                TextEdit::multiline(value)
                    .frame(false)
                    .text_color(palette.text)
                    .desired_width(width)
                    .desired_rows(rows),
            )
        })
        .inner
}

pub(super) fn field(ui: &mut Ui, label: &str, value: &mut String, secret: bool) -> Response {
    let palette = theme::palette_of(ui.ctx());
    ui.label(
        RichText::new(label)
            .font(theme::semibold(12.0))
            .color(palette.muted),
    );
    input(
        ui,
        value,
        "",
        secret,
        ui.available_width().min(360.0) - 24.0,
    )
}

pub(super) fn screen_title(ui: &mut Ui, lang: &str, eyebrow: &str, title: &str) {
    let palette = theme::palette_of(ui.ctx());
    theme::eyebrow(ui, &t(lang, eyebrow), palette.accent_bright);
    ui.add_space(2.0);
    ui.label(
        RichText::new(t(lang, title))
            .font(theme::bold(24.0))
            .color(palette.text),
    );
}
