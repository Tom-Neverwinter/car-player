//! Fallback fonts for text egui's built-in fonts can't draw (Japanese, Chinese, Korean, symbols): taken from the
//! system's own fonts, each file read only when a character first needs it.

use std::sync::{Arc, OnceLock};

use egui::{FontData, FontInsert};

/// Font files to try, in order: small symbol fonts first so a stray symbol doesn't load a 30 MB CJK file.
/// `(path, face index)`: face 0 of NotoSansCJK is Japanese, which also has every Chinese and Korean character.
const CANDIDATES: &[(&str, u32)] = &[
    // Android
    ("/system/fonts/NotoSansSymbols-Regular-Subsetted.ttf", 0),
    ("/system/fonts/NotoSansSymbols-Regular-Subsetted2.ttf", 0),
    ("/system/fonts/NotoSansCJK-Regular.ttc", 0),
    ("/system/fonts/NotoSansThai-Regular.ttf", 0),
    // Windows
    ("C:/Windows/Fonts/seguisym.ttf", 0),
    ("C:/Windows/Fonts/YuGothM.ttc", 0),
    ("C:/Windows/Fonts/msgothic.ttc", 0),
    ("C:/Windows/Fonts/malgun.ttf", 0),
    ("C:/Windows/Fonts/msyh.ttc", 0),
    // Linux
    ("/usr/share/fonts/truetype/noto/NotoSansSymbols-Regular.ttf", 0),
    ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0),
    ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 0),
];

/// Adds the system fallback fonts to `ctx`, once per context.
pub fn install(ctx: &egui::Context) {
    let flag = egui::Id::unique("fallback_fonts_installed");
    if ctx.data(|d| d.get_temp::<bool>(flag)).is_some() {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(flag, true));
    for &(path, index) in CANDIDATES {
        if !std::path::Path::new(path).exists() {
            continue;
        }
        // egui keeps a font only if it has the missing glyph, so each file is offered for every miss
        let data: OnceLock<Option<FontData>> = OnceLock::new();
        let provider = move |_req: &egui::epaint::text::FallbackRequest<'_>| {
            let fd = data.get_or_init(|| std::fs::read(path).ok().map(|b| FontData { index, ..FontData::from_owned(b) })).as_ref()?;
            Some(FontInsert { name: path.to_string(), data: fd.clone(), families: Vec::new() })
        };
        ctx.add_font_provider(Arc::new(provider));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn japanese_draws_when_the_system_has_a_font() {
        let ctx = egui::Context::default();
        super::install(&ctx);
        ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
        let font = egui::FontId::proportional(14.0);
        let have_cjk = super::CANDIDATES.iter().any(|(p, _)| (p.contains("CJK") || p.contains("Goth")) && std::path::Path::new(p).exists());
        let drawn = ctx.fonts_mut(|f| f.has_glyphs(&font, "日本語のうた 한국어 中文"));
        assert_eq!(drawn, have_cjk, "CJK fallback found: {have_cjk}");
        assert!(ctx.fonts_mut(|f| f.has_glyphs(&font, "Hello")));
    }
}

/// Text fonts to choose from: a name and the files to try (phone first, then Windows, then Linux).
pub const CHOICES: &[(&str, &[&str])] = &[
    ("Clean", &["/system/fonts/Roboto-Regular.ttf", "C:/Windows/Fonts/segoeui.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"]),
    ("Serif", &["/system/fonts/NotoSerif-Regular.ttf", "C:/Windows/Fonts/georgia.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf"]),
    ("Mono", &["/system/fonts/DroidSansMono.ttf", "C:/Windows/Fonts/consola.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"]),
    ("Rounded", &["/system/fonts/ComingSoon.ttf", "C:/Windows/Fonts/comic.ttf"]),
    ("Narrow", &["/system/fonts/CarroisGothicSC-Regular.ttf", "C:/Windows/Fonts/bahnschrift.ttf"]),
];

/// The file for a font choice on this device, if it has one.
pub fn choice_path(name: &str) -> Option<&'static str> {
    CHOICES.iter().find(|c| c.0 == name)?.1.iter().copied().find(|p| std::path::Path::new(p).exists())
}

/// Makes the chosen font (by [`CHOICES`] name; "" = egui's own) the main text font. The fallback fonts stay.
pub fn set_main(ctx: &egui::Context, name: &str) {
    let mut defs = egui::FontDefinitions::default();
    if let Some(bytes) = choice_path(name).and_then(|p| std::fs::read(p).ok()) {
        defs.font_data.insert("main".into(), Arc::new(FontData::from_owned(bytes)));
        defs.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "main".into());
    }
    ctx.set_fonts(defs);
}

#[cfg(test)]
#[test]
fn chosen_font_becomes_the_first_proportional_font() {
    let Some(name) = CHOICES.iter().map(|c| c.0).find(|n| choice_path(n).is_some()) else { return };
    let ctx = egui::Context::default();
    set_main(&ctx, name);
    ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
    let first = ctx.fonts(|f| f.definitions().families[&egui::FontFamily::Proportional][0].clone());
    assert_eq!(first, "main");
}

#[cfg(test)]
#[test]
fn symbols_draw_with_every_font_choice() {
    // egui's bundled fonts only (no install()): the phone has no Segoe UI Symbol to fall back on
    for name in std::iter::once("").chain(CHOICES.iter().map(|c| c.0)) {
        let ctx = egui::Context::default();
        set_main(&ctx, name);
        ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
        let font = egui::FontId::proportional(15.0);
        assert!(ctx.fonts_mut(|f| f.has_glyphs(&font, "⏵⏷👍")), "font choice {name:?}");
    }
}
