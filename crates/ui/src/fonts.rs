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
