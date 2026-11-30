use encoding_rs::{GBK, UTF_16LE};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedRobocopyLine {
    FileCopied {
        bytes: u64,
        path: String,
    },
    ErrorDetected {
        error_code: Option<u32>,
        path: String,
        reason: String,
    },
    LogInfo(String),
}

/// Decodes raw bytes from robocopy stdout/log across UTF-16LE, UTF-8, and GBK (CP936).
pub fn decode_robocopy_bytes(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }

    // 1. UTF-16LE BOM
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let (decoded, _, _) = UTF_16LE.decode(&bytes[2..]);
        return decoded.into_owned();
    }

    // 2. Heuristic UTF-16LE (common when robocopy /UNICODE writes without repeating BOM per chunk)
    if bytes.len() >= 4 && bytes.len().is_multiple_of(2) {
        let odd_zeros = bytes.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
        let pairs = bytes.len() / 2;
        if odd_zeros * 10 >= pairs * 4 {
            let (decoded, _, _) = UTF_16LE.decode(bytes);
            return decoded.into_owned();
        }
    }

    // 3. Valid UTF-8
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_string();
    }

    // 4. Fallback to GBK (CP936 — default console encoding on Simplified Chinese Windows)
    let (decoded, _, _) = GBK.decode(bytes);
    decoded.into_owned()
}

pub fn explain_windows_error(code: Option<u32>, raw_reason: &str) -> String {
    let trimmed = raw_reason.trim();
    match code {
        Some(5) => "拒绝访问（权限不足或目标文件为系统受保护只读文件）".to_string(),
        Some(32) => "文件正被其他程序占用（例如微信/QQ/浏览器正在运行）".to_string(),
        Some(2) | Some(3) => "找不到源文件或路径（文件可能已被移动或删除）".to_string(),
        Some(53) | Some(64) => "网络共享连接中断，请检查局域网连接".to_string(),
        Some(112) => "目标磁盘空间不足".to_string(),
        Some(123) => "文件名、目录名或卷标语法不支持".to_string(),
        _ if !trimmed.is_empty() => trimmed.to_string(),
        _ => "Robocopy 复制失败".to_string(),
    }
}

#[derive(Debug, Default)]
struct PendingError {
    error_code: Option<u32>,
    path: String,
}

/// Stateful line-by-line parser for Robocopy output (supports /NC /BYTES as well as localized labels and multi-line ERROR blocks).
#[derive(Debug, Default)]
pub struct RobocopyLineParser {
    pending_error: Option<PendingError>,
}

impl RobocopyLineParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Flushes any pending multi-line error that did not receive a second detail line.
    pub fn flush(&mut self) -> Option<ParsedRobocopyLine> {
        self.pending_error.take().map(|err| ParsedRobocopyLine::ErrorDetected {
            error_code: err.error_code,
            path: err.path,
            reason: explain_windows_error(err.error_code, ""),
        })
    }

    pub fn parse_line(&mut self, raw_line: &str) -> Vec<ParsedRobocopyLine> {
        let mut out = Vec::new();
        let line = raw_line.trim_end_matches(&['\r', '\n'][..]);
        let trimmed = line.trim();

        if trimmed.is_empty() {
            return out;
        }

        // If previous line was a Robocopy ERROR header, this line is usually the OS error description
        if let Some(pending) = self.pending_error.take() {
            // Check if current line itself is another ERROR header or a copied file line
            if let Some(next_err) = parse_error_header(trimmed) {
                out.push(ParsedRobocopyLine::ErrorDetected {
                    error_code: pending.error_code,
                    path: pending.path,
                    reason: explain_windows_error(pending.error_code, ""),
                });
                self.pending_error = Some(next_err);
                return out;
            }
            if let Some(file_evt) = parse_copied_file_line(line) {
                out.push(ParsedRobocopyLine::ErrorDetected {
                    error_code: pending.error_code,
                    path: pending.path,
                    reason: explain_windows_error(pending.error_code, ""),
                });
                out.push(file_evt);
                return out;
            }

            out.push(ParsedRobocopyLine::ErrorDetected {
                error_code: pending.error_code,
                path: pending.path,
                reason: explain_windows_error(pending.error_code, trimmed),
            });
            return out;
        }

        if let Some(err_hdr) = parse_error_header(trimmed) {
            self.pending_error = Some(err_hdr);
            return out;
        }

        if let Some(file_evt) = parse_copied_file_line(line) {
            out.push(file_evt);
            return out;
        }

        out.push(ParsedRobocopyLine::LogInfo(trimmed.to_string()));
        out
    }
}

fn parse_error_header(trimmed: &str) -> Option<PendingError> {
    // Examples:
    // "2026/11/30 16:00:01 ERROR 32 (0x00000020) Copying File \\192.168.1.5\share\MicroMsg.db"
    // "2026/11/30 16:00:01 错误 32 (0x00000020) 正在复制文件 \\192.168.1.5\share\MicroMsg.db"
    // "2026/11/30 16:00:01 ERROR 5 (0x00000005) Accessing Source Directory C:\Users\..."
    let (marker_idx, marker_len) = if let Some(idx) = trimmed.find(" ERROR ") {
        (idx, " ERROR ".len())
    } else if let Some(idx) = trimmed.find(" 错误 ") {
        (idx, " 错误 ".len())
    } else if trimmed.starts_with("ERROR ") {
        (0, "ERROR ".len())
    } else if trimmed.starts_with("错误 ") {
        (0, "错误 ".len())
    } else {
        return None;
    };

    let after = &trimmed[marker_idx + marker_len..];
    let mut tokens = after.split_whitespace();
    let code = tokens.next().and_then(|t| t.parse::<u32>().ok());

    // Locate the path portion (starts at UNC "\\" or Windows drive "X:\")
    let path = if let Some(unc_pos) = after.find(r"\\") {
        after[unc_pos..].trim().to_string()
    } else if let Some(drive_pos) = find_drive_path_start(after) {
        after[drive_pos..].trim().to_string()
    } else {
        after.trim().to_string()
    };

    Some(PendingError {
        error_code: code,
        path,
    })
}

fn find_drive_path_start(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    (0..bytes.len().saturating_sub(2))
        .find(|&i| bytes[i].is_ascii_alphabetic() && bytes[i + 1] == b':' && bytes[i + 2] == b'\\')
}

fn parse_copied_file_line(line: &str) -> Option<ParsedRobocopyLine> {
    // Robocopy stdout with /NC /BYTES produces:
    //   "\t\t   1048576\t\\192.168.1.10\share\folder\file.zip"
    // Or without /NC (has class label):
    //   "\t    New File  \t\t   1048576\tC:\path\file.txt"
    //   "\t    新文件  \t\t   2048\t\\192.168.1.10\share\中文文件.docx"
    let segments: Vec<&str> = line
        .split('\t')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    if segments.is_empty() {
        return None;
    }

    // Try finding (size_token, path_token) in tab-separated segments
    if segments.len() >= 2 {
        // Case A (/NC /BYTES): [size, path]
        if let Ok(bytes) = segments[0].replace(',', "").parse::<u64>() {
            let path = segments[1..].join(" ");
            if looks_like_path(&path) {
                return Some(ParsedRobocopyLine::FileCopied { bytes, path });
            }
        }
        // Case B (with class label): [class, size, path]
        if segments.len() >= 3 {
            if let Ok(bytes) = segments[1].replace(',', "").parse::<u64>() {
                let path = segments[2..].join(" ");
                if looks_like_path(&path) {
                    return Some(ParsedRobocopyLine::FileCopied { bytes, path });
                }
            }
        }
    }

    // Fallback: whitespace-separated (e.g. spaces instead of tabs)
    let trimmed = line.trim();
    if let Some((first, rest)) = trimmed.split_once(char::is_whitespace) {
        if let Ok(bytes) = first.replace(',', "").parse::<u64>() {
            let path = rest.trim();
            if looks_like_path(path) {
                return Some(ParsedRobocopyLine::FileCopied {
                    bytes,
                    path: path.to_string(),
                });
            }
        }
    }

    None
}

fn looks_like_path(s: &str) -> bool {
    let bytes = s.as_bytes();
    s.starts_with(r"\\")
        || s.starts_with('/')
        || (bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_gbk_chinese_path_without_garbling() {
        let original = "\t\t   204800\t\\\\192.168.1.10\\LANSwift_1\\工作文档\\季度汇报 2026.xlsx";
        let (gbk_bytes, _, had_errors) = GBK.encode(original);
        assert!(!had_errors);
        let decoded = decode_robocopy_bytes(&gbk_bytes);
        assert_eq!(decoded, original);

        let mut parser = RobocopyLineParser::new();
        let parsed = parser.parse_line(&decoded);
        assert_eq!(
            parsed,
            vec![ParsedRobocopyLine::FileCopied {
                bytes: 204800,
                path: r"\\192.168.1.10\LANSwift_1\工作文档\季度汇报 2026.xlsx".to_string(),
            }]
        );
    }

    #[test]
    fn decode_utf16le_with_bom() {
        let text = "\t\t   4096\tC:\\Users\\Alice\\文档\\测试.txt\n";
        let mut raw = vec![0xFFu8, 0xFEu8];
        for unit in text.encode_utf16() {
            raw.extend_from_slice(&unit.to_le_bytes());
        }
        let decoded = decode_robocopy_bytes(&raw);
        assert!(decoded.contains("测试.txt"));
    }

    #[test]
    fn parse_english_and_chinese_multiline_errors() {
        let mut parser = RobocopyLineParser::new();

        // English ERROR 32
        assert!(parser
            .parse_line(r"2026/11/30 16:00:01 ERROR 32 (0x00000020) Copying File \\192.168.1.5\LANSwift_1\Msg\MicroMsg.db")
            .is_empty());
        let res = parser.parse_line("The process cannot access the file because it is being used by another process.");
        assert_eq!(
            res,
            vec![ParsedRobocopyLine::ErrorDetected {
                error_code: Some(32),
                path: r"\\192.168.1.5\LANSwift_1\Msg\MicroMsg.db".to_string(),
                reason: "文件正被其他程序占用（例如微信/QQ/浏览器正在运行）".to_string(),
            }]
        );

        // Chinese 错误 5
        assert!(parser
            .parse_line(r"2026/11/30 16:00:02 错误 5 (0x00000005) 正在复制文件 \\192.168.1.5\LANSwift_1\秘密.txt")
            .is_empty());
        let res2 = parser.parse_line("拒绝访问。");
        assert_eq!(
            res2,
            vec![ParsedRobocopyLine::ErrorDetected {
                error_code: Some(5),
                path: r"\\192.168.1.5\LANSwift_1\秘密.txt".to_string(),
                reason: "拒绝访问（权限不足或目标文件为系统受保护只读文件）".to_string(),
            }]
        );
    }

    #[test]
    fn parse_class_labeled_line() {
        let mut parser = RobocopyLineParser::new();
        let out = parser.parse_line("\t    新文件  \t\t   1048576\t\\\\192.168.1.2\\LANSwift_0\\安装包.exe");
        assert_eq!(
            out,
            vec![ParsedRobocopyLine::FileCopied {
                bytes: 1048576,
                path: r"\\192.168.1.2\LANSwift_0\安装包.exe".to_string(),
            }]
        );
    }
}
