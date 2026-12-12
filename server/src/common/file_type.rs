use infer;
use num_enum::TryFromPrimitive;
use serde::{Deserialize, Serialize};

// noinspection SpellCheckingInspection
/// 文件类型枚举
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TryFromPrimitive, Serialize, Deserialize)]
pub enum FileType {
    UNKNOWN = 0,

    // Images 0x0000001..=0x0ffffff
    JPEG = 0x0000001,
    PNG = 0x0000002,
    WEBP = 0x0000003,
    GIF = 0x0000004,
    AVIF = 0x0000005,
    HEIC = 0x0000006,
    PSD = 0x0000007,

    // Videos 0x1000001..=0x1ffffff
    MP4 = 0x1000001,
    MKV = 0x1000002,
    WEBM = 0x1000003,
    AVI = 0x1000004,
    MOV = 0x1000005,
}

/// 文件类别
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TryFromPrimitive, Serialize, Deserialize)]
pub enum FileKind {
    UNKNOWN = 0xff,
    IMAGE = 0x00,
    VIDEO = 0x01,
}

impl FileType {
    pub fn from_code(code: i32) -> FileType {
        FileType::try_from(code).unwrap_or(FileType::UNKNOWN)
    }

    pub fn to_code(&self) -> i32 {
        *self as i32
    }

    pub fn kind(&self) -> FileKind {
        match self {
            FileType::UNKNOWN => FileKind::UNKNOWN,
            _ => FileKind::from_code(self.to_code() >> 24),
        }
    }

    pub fn from_bytes(buf: &[u8]) -> FileType {
        detect_file_type(buf)
    }

    /// 返回文件扩展名
    pub fn extension(&self) -> &'static str {
        match self {
            FileType::UNKNOWN => "bin",

            // Images
            FileType::JPEG => "jpg",
            FileType::PNG => "png",
            FileType::WEBP => "webp",
            FileType::GIF => "gif",
            FileType::AVIF => "avif",
            FileType::HEIC => "heic",
            FileType::PSD => "psd",

            // Videos
            FileType::MP4 => "mp4",
            FileType::MKV => "mkv",
            FileType::WEBM => "webm",
            FileType::AVI => "avi",
            FileType::MOV => "mov",
        }
    }
}

impl FileKind {
    pub fn from_code(code: i32) -> FileKind {
        FileKind::try_from(code).unwrap_or(FileKind::UNKNOWN)
    }
}

/// 根据文件内容检测类型
pub fn detect_file_type(buf: &[u8]) -> FileType {
    if let Some(kind) = infer::get(buf) {
        match kind.mime_type() {
            "image/jpeg" => FileType::JPEG,
            "image/png" => FileType::PNG,
            "image/webp" => FileType::WEBP,
            "image/gif" => FileType::GIF,
            "image/avif" => FileType::AVIF,
            "image/heic" => FileType::HEIC,
            "image/vnd.adobe.photoshop" => FileType::PSD,
            "video/mp4" => FileType::MP4,
            "video/x-matroska" => FileType::MKV,
            "video/webm" => FileType::WEBM,
            "video/avi" => FileType::AVI,
            "video/quicktime" => FileType::MOV,
            _ => FileType::UNKNOWN,
        }
    } else {
        FileType::UNKNOWN
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_types_map_to_expected_kinds_and_extensions() {
        assert_eq!(FileType::PNG.kind(), FileKind::IMAGE);
        assert_eq!(FileType::PNG.extension(), "png");
        assert_eq!(FileType::MP4.kind(), FileKind::VIDEO);
        assert_eq!(FileType::MP4.extension(), "mp4");
        assert_eq!(FileType::UNKNOWN.kind(), FileKind::UNKNOWN);
        assert_eq!(FileType::from_code(-1), FileType::UNKNOWN);
        assert_eq!(FileKind::from_code(99), FileKind::UNKNOWN);
    }

    #[test]
    fn detection_recognizes_common_signatures_and_unknown_data() {
        assert_eq!(
            FileType::from_bytes(b"\x89PNG\r\n\x1a\nrest"),
            FileType::PNG
        );
        assert_eq!(
            FileType::from_bytes(b"\xff\xd8\xff\xe0rest"),
            FileType::JPEG
        );
        assert_eq!(FileType::from_bytes(b"not-media"), FileType::UNKNOWN);
    }
}
