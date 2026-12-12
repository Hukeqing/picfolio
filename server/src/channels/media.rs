//! Controlled local media access and bounded image preparation, independent of Bot APIs.
use super::*;
use super::{delivery::MediaItem, distribution::picture};
use std::path::{Component, PathBuf};
pub(super) struct MediaFile {
    pub filename: String,
    pub mime: &'static str,
    pub bytes: Vec<u8>,
    pub dimensions: Option<(u32, u32)>,
}
impl ChannelService {
    pub(super) fn load_media(
        &self,
        r: &SendRequest,
        item: &MediaItem,
    ) -> Result<MediaFile, KError> {
        let c = self.core.db.get().map_err(err)?;
        let p = picture(&c, item.id)?.ok_or_else(|| bad("image unavailable"))?;
        drop(c);
        if p.hash != item.hash {
            return Err(bad("image changed"));
        }
        let relative = PathBuf::from(&p.path);
        if relative
            .components()
            .any(|v| !matches!(v, Component::Normal(_)))
        {
            return Err(bad("unsafe image path"));
        }
        let root = self.core.config.data_dir().canonicalize().map_err(err)?;
        let path = root.join(relative).canonicalize().map_err(err)?;
        if !path.starts_with(&root) {
            return Err(bad("unsafe image path"));
        }
        if r.media_mode == "original" {
            if std::fs::metadata(&path).map_err(err)?.len() > 50 * 1024 * 1024 {
                return Err(bad("图片文件超过50MiB"));
            }
            let filename = format!(
                "item-{}.{}",
                p.id,
                path.extension().and_then(|v| v.to_str()).unwrap_or("bin")
            );
            return Ok(MediaFile {
                filename,
                mime: "application/octet-stream",
                dimensions: None,
                bytes: std::fs::read(path).map_err(err)?,
            });
        }
        let (file_type, height): (i32, Option<i32>) = self
            .core
            .db
            .get()
            .map_err(err)?
            .query_row(
                "SELECT file_type,height FROM items WHERE id=?1 AND deleted_at IS NULL",
                [item.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(err)?;
        let small = file_type != FileType::PSD as i32 && height.is_some_and(|h| h > 0 && h < 360);
        let root = if small {
            self.core.config.data_dir()
        } else {
            self.core.config.cache_dir().join("snapshot")
        }
        .canonicalize()
        .map_err(err)?;
        let selected = if small {
            root.join(&p.path)
        } else {
            root.join(PathBuf::from(&p.path).with_extension("png"))
        }
        .canonicalize()
        .map_err(|_| bad("缩略图尚未生成"))?;
        if !selected.starts_with(root) {
            return Err(bad("unsafe thumbnail path"));
        }
        let dimensions = image::ImageReader::open(&selected)
            .map_err(err)?
            .with_guessed_format()
            .map_err(err)?
            .into_dimensions()
            .map_err(err)?;
        let bytes = std::fs::read(&selected).map_err(err)?;
        let (filename, mime) = if small {
            (
                format!(
                    "preview.{}",
                    selected
                        .extension()
                        .and_then(|v| v.to_str())
                        .unwrap_or("bin")
                ),
                "application/octet-stream",
            )
        } else {
            ("preview.png".into(), "image/png")
        };
        Ok(MediaFile {
            filename,
            mime,
            dimensions: Some(dimensions),
            bytes,
        })
    }
}
