//! Wallpaper da tela inicial. O usuário escolhe uma imagem; o Kite a reduz (no máximo
//! 2560×1600) e a regrava como JPEG em `<dados>/wallpaper.jpg`. Isso limita o disco e, mais
//! importante, a RAM da webview que a decodifica (um 4K cru passaria de 30 MB decodificado).
//!
//! A imagem é servida pelo protocolo interno em `/wallpaper?t=<token>&v=<versão>`, só a quem
//! tem o token da execução (as páginas web não têm), e o shell a usa como `background-image`.

use std::path::PathBuf;

use serde::Serialize;
use tauri::http::{Request, Response, header::CONTENT_TYPE};
use tauri::{AppHandle, Manager, Runtime};

use crate::storage::{Db, settings};
use crate::tabs::InternalToken;

pub const KEY_DIM: &str = "wallpaper.dim";
pub const KEY_BLUR: &str = "wallpaper.blur";
const DEFAULT_DIM: u8 = 35;
const DEFAULT_BLUR: u8 = 24;
const MAX_DIM: u8 = 80;
const MAX_BLUR: u8 = 60;

/// Arquivos de origem maiores que isso são recusados antes de decodificar.
const MAX_SOURCE_BYTES: u64 = 40 * 1024 * 1024;
const MAX_WIDTH: u32 = 2560;
const MAX_HEIGHT: u32 = 1600;
const JPEG_QUALITY: u8 = 85;

/// Caminho do protocolo que serve a imagem.
pub const PATH: &str = "/wallpaper";

fn file_path<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    crate::storage::data_dir(app).map(|dir| dir.join("wallpaper.jpg"))
}

/// Decodifica, reduz para caber em 2560×1600 e regrava como JPEG.
pub fn process(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let image = image::load_from_memory(bytes)
        .map_err(|e| format!("não consegui abrir essa imagem: {e}"))?;
    let image = if image.width() > MAX_WIDTH || image.height() > MAX_HEIGHT {
        image.resize(MAX_WIDTH, MAX_HEIGHT, image::imageops::FilterType::Triangle)
    } else {
        image
    };
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&image.to_rgb8())
        .map_err(|e| format!("não consegui salvar a imagem: {e}"))?;
    Ok(out)
}

/// O que o shell precisa para desenhar o wallpaper.
#[derive(Debug, Clone, Serialize)]
pub struct WallpaperInfo {
    /// Endereço da imagem; `None` = sem wallpaper.
    pub url: Option<String>,
    /// Escurecimento da imagem, 0–80 (%).
    pub dim: u8,
    /// Desfoque aplicado à barra lateral, 0–60 (px).
    pub blur: u8,
}

fn clamp(value: u8, max: u8) -> u8 {
    value.min(max)
}

fn read_style(db: &Db) -> (u8, u8) {
    let read = |key: &str, default: u8, max: u8| {
        db.with(|c| settings::get(c, key))
            .ok()
            .flatten()
            .and_then(|v| v.parse::<u8>().ok())
            .map_or(default, |v| clamp(v, max))
    };
    (
        read(KEY_DIM, DEFAULT_DIM, MAX_DIM),
        read(KEY_BLUR, DEFAULT_BLUR, MAX_BLUR),
    )
}

/// Versão da imagem (muda a cada troca): vai na URL para furar o cache.
fn version(path: &std::path::Path) -> Option<u128> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis())
}

/// Origem do protocolo interno como o WebView2 a enxerga (no Windows vira `http://kite.localhost`).
const ORIGIN: &str = if cfg!(windows) {
    "http://kite.localhost"
} else {
    "kite://localhost"
};

fn info<R: Runtime>(app: &AppHandle<R>) -> WallpaperInfo {
    let (dim, blur) = read_style(&app.state::<Db>());
    let url = file_path(app).and_then(|path| {
        let v = version(&path)?;
        let token = app.state::<InternalToken>();
        Some(format!("{ORIGIN}{PATH}?t={}&v={v}", token.as_str()))
    });
    WallpaperInfo { url, dim, blur }
}

#[tauri::command]
pub fn wallpaper_info<R: Runtime>(app: AppHandle<R>) -> WallpaperInfo {
    info(&app)
}

/// Abre o seletor de arquivos, reduz a imagem escolhida e a adota. Se o usuário cancelar,
/// devolve o estado atual sem mudar nada.
#[tauri::command]
pub async fn wallpaper_choose<R: Runtime>(app: AppHandle<R>) -> Result<WallpaperInfo, String> {
    let target = file_path(&app).ok_or("sem diretório de dados")?;
    let worker = tauri::async_runtime::spawn_blocking(move || -> Result<bool, String> {
        let Some(picked) = rfd::FileDialog::new()
            .set_title("Escolher wallpaper")
            .add_filter("Imagens", &["jpg", "jpeg", "png", "webp"])
            .pick_file()
        else {
            return Ok(false);
        };
        let size = std::fs::metadata(&picked).map_err(|e| e.to_string())?.len();
        if size > MAX_SOURCE_BYTES {
            return Err("essa imagem é grande demais (limite de 40 MB)".into());
        }
        let jpeg = process(&std::fs::read(&picked).map_err(|e| e.to_string())?)?;
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        // Grava num temporário e renomeia: nunca deixa um wallpaper pela metade.
        let tmp = target.with_extension("jpg.tmp");
        std::fs::write(&tmp, jpeg).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
        Ok(true)
    });
    worker.await.map_err(|e| e.to_string())??;
    Ok(info(&app))
}

#[tauri::command]
pub fn wallpaper_clear<R: Runtime>(app: AppHandle<R>) -> WallpaperInfo {
    if let Some(path) = file_path(&app) {
        let _ = std::fs::remove_file(path);
    }
    info(&app)
}

#[tauri::command]
pub fn set_wallpaper_style<R: Runtime>(
    app: AppHandle<R>,
    dim: u8,
    blur: u8,
) -> Result<WallpaperInfo, String> {
    app.state::<Db>()
        .with(|c| {
            settings::set(c, KEY_DIM, &clamp(dim, MAX_DIM).to_string())?;
            settings::set(c, KEY_BLUR, &clamp(blur, MAX_BLUR).to_string())
        })
        .map_err(|e| e.to_string())?;
    Ok(info(&app))
}

/// Atende `GET /wallpaper?t=<token>&v=<versão>`. Sem o token certo, 404 (não revela que existe).
pub fn respond<R: Runtime>(app: &AppHandle<R>, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let not_found = || {
        Response::builder()
            .status(404)
            .body(Vec::new())
            .expect("resposta válida")
    };
    let token = app.state::<InternalToken>();
    if !has_token(request.uri().query(), token.as_str()) {
        return not_found();
    }
    let Some(bytes) = file_path(app).and_then(|path| std::fs::read(path).ok()) else {
        return not_found();
    };
    Response::builder()
        .status(200)
        .header(CONTENT_TYPE, "image/jpeg")
        // A URL traz a versão: pode ficar em cache até trocar de imagem.
        .header("Cache-Control", "private, max-age=31536000, immutable")
        .body(bytes)
        .expect("resposta válida")
}

/// A query tem `t=<token>` exatamente igual ao esperado.
fn has_token(query: Option<&str>, token: &str) -> bool {
    query
        .into_iter()
        .flat_map(|q| q.split('&'))
        .filter_map(|pair| pair.split_once('='))
        .any(|(key, value)| key == "t" && value == token)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image)
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn big_images_are_shrunk_to_fit_and_become_jpeg() {
        let jpeg = process(&png(3200, 1800)).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8], "assinatura JPEG");
        let decoded = image::load_from_memory(&jpeg).unwrap();
        assert!(decoded.width() <= MAX_WIDTH && decoded.height() <= MAX_HEIGHT);
        // Mantém a proporção 16:9.
        let ratio = f64::from(decoded.width()) / f64::from(decoded.height());
        assert!((ratio - 16.0 / 9.0).abs() < 0.02, "{ratio}");
    }

    #[test]
    fn small_images_are_not_enlarged() {
        let decoded = image::load_from_memory(&process(&png(800, 600)).unwrap()).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (800, 600));
    }

    #[test]
    fn garbage_is_refused_with_a_message() {
        let error = process(b"isto nao e uma imagem").unwrap_err();
        assert!(error.contains("não consegui abrir"));
    }

    #[test]
    fn only_the_exact_token_unlocks_the_image() {
        assert!(has_token(Some("t=abc&v=1"), "abc"));
        assert!(has_token(Some("v=1&t=abc"), "abc"));
        assert!(!has_token(Some("t=abcd&v=1"), "abc"));
        assert!(!has_token(Some("v=1"), "abc"));
        assert!(!has_token(None, "abc"));
    }

    #[test]
    fn style_values_are_clamped() {
        assert_eq!(clamp(200, MAX_DIM), MAX_DIM);
        assert_eq!(clamp(10, MAX_DIM), 10);
    }

    #[test]
    fn style_defaults_and_garbled_values() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(read_style(&db), (DEFAULT_DIM, DEFAULT_BLUR));
        db.with(|c| {
            settings::set(c, KEY_DIM, "999")?;
            settings::set(c, KEY_BLUR, "lixo")
        })
        .unwrap();
        assert_eq!(
            read_style(&db),
            (DEFAULT_DIM, DEFAULT_BLUR),
            "999 não cabe em u8"
        );
        db.with(|c| settings::set(c, KEY_DIM, "200")).unwrap();
        assert_eq!(read_style(&db).0, MAX_DIM);
    }
}
