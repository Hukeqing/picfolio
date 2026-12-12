//! Shared subscription and diff-group policy; no provider API or message limits.
use super::delivery::MediaItem;
use super::*;
#[derive(Clone)]
pub(super) struct Picture {
    pub id: i64,
    pub name: String,
    pub hash: String,
    pub path: String,
    pub created: i64,
    pub sources: String,
    pub diff_cover_id: Option<i64>,
}
pub(super) fn picture(c: &Connection, id: i64) -> Result<Option<Picture>, KError> {
    let raw = c.query_row(
        "SELECT id,name,hash,file_path,created_at,source_url,file_type,diff_cover_id FROM items WHERE id=?1 AND deleted_at IS NULL",
        [id],
        |row| {
            Ok((Picture {
                id: row.get(0)?, name: row.get(1)?, hash: row.get(2)?, path: row.get(3)?,
                created: row.get(4)?, sources: row.get::<_, Option<String>>(5)?.unwrap_or_default(), diff_cover_id: row.get(7)?,
            }, row.get::<_, i32>(6)?))
        },
    ).optional().map_err(err)?;
    Ok(raw.and_then(|(p, t)| (FileType::from_code(t).kind() == FileKind::IMAGE).then_some(p)))
}
// Shared channel policy: only cover events trigger distribution; adapters receive
// the complete, cover-first group rather than deciding which members to send.
pub(super) fn distribution_media(c: &Connection, id: i64) -> Result<Vec<MediaItem>, KError> {
    let pic = picture(c, id)?.ok_or_else(|| bad("图片不可用"))?;
    if pic.diff_cover_id.is_some_and(|cover| cover != id) {
        return Err(bad("请选择差分组首图"));
    }
    let mut media = vec![MediaItem { id, hash: pic.hash }];
    if pic.diff_cover_id == Some(id) {
        let mut stmt = c.prepare("SELECT id,hash FROM items WHERE diff_cover_id=?1 AND id<>?1 AND deleted_at IS NULL ORDER BY diff_position, id").map_err(err)?;
        let members = stmt
            .query_map([id], |row| {
                Ok(MediaItem {
                    id: row.get(0)?,
                    hash: row.get(1)?,
                })
            })
            .map_err(err)?;
        for member in members {
            media.push(member.map_err(err)?);
        }
    }
    Ok(media)
}
pub(super) fn thumbnails_ready(
    c: &Connection,
    id: i64,
    config: &AppConfig,
) -> Result<bool, KError> {
    for item in distribution_media(c, id)? {
        let (path, file_type, height): (String, i32, Option<i32>) = c
            .query_row(
                "SELECT file_path,file_type,height FROM items WHERE id=?1 AND deleted_at IS NULL",
                [item.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(err)?;
        let relative = std::path::Path::new(&path);
        if relative
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return Ok(false);
        }
        let target =
            if file_type != FileType::PSD as i32 && height.is_some_and(|h| h > 0 && h < 360) {
                config.data_dir().join(relative)
            } else {
                config
                    .cache_dir()
                    .join("snapshot")
                    .join(relative.with_extension("png"))
            };
        if !target.is_file() {
            return Ok(false);
        }
    }
    Ok(true)
}
pub(super) fn matches(
    c: &Connection,
    id: i64,
    condition: &Condition,
    config: &AppConfig,
) -> Result<bool, KError> {
    validate_tags(c, condition)?;
    for step in &condition.steps {
        if step.thumbnail_ready {
            if !thumbnails_ready(c, id, config)? {
                return Ok(false);
            }
            continue;
        }
        let mut any = false;
        for tag in &step.tag_ids {
            let sql = if step.include_descendants {
                "WITH RECURSIVE tree(id) AS (SELECT id FROM tags WHERE id=?1 AND is_delete=0 UNION SELECT t.id FROM tags t JOIN tree ON t.parent_id=tree.id WHERE t.is_delete=0) SELECT EXISTS(SELECT 1 FROM item_tags it JOIN tree ON tree.id=it.tag_id WHERE it.item_id=?2)"
            } else {
                "SELECT EXISTS(SELECT 1 FROM item_tags it JOIN tags t ON t.id=it.tag_id WHERE it.tag_id=?1 AND it.item_id=?2 AND t.is_delete=0)"
            };
            if c.query_row(sql, params![tag, id], |r| r.get::<_, bool>(0))
                .map_err(err)?
            {
                any = true;
                break;
            }
        }
        if !any {
            return Ok(false);
        }
    }
    Ok(true)
}
pub(super) fn admin_exists(c: &Connection, id: i32) -> Result<bool, KError> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id=?1 AND role>=5)",
        [id],
        |r| r.get(0),
    )
    .map_err(err)
}
pub(super) fn render(c: &Connection, p: &Picture, template: &str) -> Result<String, KError> {
    validate_template(template)?;
    let mut stmt=c.prepare("SELECT t.name FROM tags t JOIN item_tags it ON it.tag_id=t.id WHERE it.item_id=?1 AND t.is_delete=0 ORDER BY t.id").map_err(err)?;
    let tags = stmt
        .query_map([p.id], |r| r.get::<_, String>(0))
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?
        .into_iter()
        .map(|tag| format!("#{tag}"))
        .collect::<Vec<_>>()
        .join(" ");
    let sources: Vec<Value> = serde_json::from_str(&p.sources).unwrap_or_default();
    let mut urls = Vec::new();
    for v in sources {
        if let Some(s) = v.get("url").and_then(Value::as_str) {
            if !urls.contains(&s.to_owned()) {
                urls.push(s.to_owned());
            }
        }
    }
    let time = chrono::DateTime::from_timestamp(p.created, 0)
        .map(|v| v.to_rfc3339())
        .unwrap_or_default();
    let id = p.id.to_string();
    let sources = urls.join("\n");
    let values = [
        ("name", p.name.as_str()),
        ("item_id", id.as_str()),
        ("tags", tags.as_str()),
        ("source_urls", sources.as_str()),
        ("created_at", time.as_str()),
        ("detail_url", ""),
    ];
    let mut output = String::new();
    let mut rest = template;
    while let Some(a) = rest.find("{{") {
        output.push_str(&rest[..a]);
        let b = rest[a + 2..]
            .find("}}")
            .ok_or_else(|| bad("invalid template"))?;
        let key = rest[a + 2..a + 2 + b].trim();
        output.push_str(
            values
                .iter()
                .find(|v| v.0 == key)
                .ok_or_else(|| bad("unknown variable"))?
                .1,
        );
        rest = &rest[a + 2 + b + 2..];
    }
    output.push_str(rest);
    if output.len() > 16384 {
        return Err(bad("消息超过16KiB"));
    }
    Ok(output)
}
