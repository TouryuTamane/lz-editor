use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const SESSION_MAGIC: &[u8; 8] = b"LZSESS01";

#[derive(Debug, Clone, PartialEq)]
pub struct SavedBufferState {
    pub file_path: Option<PathBuf>,
    pub text: String,
    pub dirty: bool,
    pub cursor_line: usize,
    pub cursor_col: usize,
    pub scroll_y: f32,
    pub markdown_view: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionSnapshot {
    pub active_buf: usize,
    pub mode_is_filer: bool,
    pub filer_left_dir: PathBuf,
    pub filer_right_dir: PathBuf,
    pub font_size: f32,
    pub internal_clipboard: String,
    pub buffers: Vec<SavedBufferState>,
}

impl SessionSnapshot {
    pub fn has_any_dirty_buffer(&self) -> bool {
        self.buffers.iter().any(|b| b.dirty)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(256);
        out.extend_from_slice(SESSION_MAGIC);
        write_u64(&mut out, self.active_buf as u64);
        write_bool(&mut out, self.mode_is_filer);
        write_path(&mut out, &self.filer_left_dir);
        write_path(&mut out, &self.filer_right_dir);
        out.extend_from_slice(&self.font_size.to_le_bytes());
        write_str(&mut out, &self.internal_clipboard);
        write_u64(&mut out, self.buffers.len() as u64);
        for buf in &self.buffers {
            match &buf.file_path {
                Some(p) => {
                    write_bool(&mut out, true);
                    write_path(&mut out, p);
                }
                None => {
                    write_bool(&mut out, false);
                }
            }
            write_str(&mut out, &buf.text);
            write_bool(&mut out, buf.dirty);
            write_u64(&mut out, buf.cursor_line as u64);
            write_u64(&mut out, buf.cursor_col as u64);
            out.extend_from_slice(&buf.scroll_y.to_le_bytes());
            write_bool(&mut out, buf.markdown_view);
        }
        out
    }

    pub fn decode(mut data: &[u8]) -> io::Result<Self> {
        let mut magic = [0u8; 8];
        data.read_exact(&mut magic)?;
        if &magic != SESSION_MAGIC {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid session magic",
            ));
        }
        let active_buf = read_u64(&mut data)? as usize;
        let mode_is_filer = read_bool(&mut data)?;
        let filer_left_dir = read_path(&mut data)?;
        let filer_right_dir = read_path(&mut data)?;
        let font_size = read_f32(&mut data)?;
        let internal_clipboard = read_str(&mut data)?;
        let count = read_u64(&mut data)? as usize;
        if count > 4096 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "excessive buffer count in session",
            ));
        }
        let mut buffers = Vec::with_capacity(count);
        for _ in 0..count {
            let has_path = read_bool(&mut data)?;
            let file_path = if has_path {
                Some(read_path(&mut data)?)
            } else {
                None
            };
            let text = read_str(&mut data)?;
            let dirty = read_bool(&mut data)?;
            let cursor_line = read_u64(&mut data)? as usize;
            let cursor_col = read_u64(&mut data)? as usize;
            let scroll_y = read_f32(&mut data)?;
            let markdown_view = read_bool(&mut data)?;
            buffers.push(SavedBufferState {
                file_path,
                text,
                dirty,
                cursor_line,
                cursor_col,
                scroll_y,
                markdown_view,
            });
        }
        Ok(Self {
            active_buf,
            mode_is_filer,
            filer_left_dir,
            filer_right_dir,
            font_size,
            internal_clipboard,
            buffers,
        })
    }

    pub fn save_atomic(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let tmp_path = path.with_extension(format!("tmp.{}", std::process::id()));
        let bytes = self.encode();
        {
            #[cfg(unix)]
            let mut file = {
                use std::os::unix::fs::OpenOptionsExt;
                fs::OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .mode(0o600)
                    .open(&tmp_path)?
            };
            #[cfg(not(unix))]
            let mut file = fs::File::create(&tmp_path)?;

            file.write_all(&bytes)?;
            file.flush()?;
        }
        fs::rename(&tmp_path, path)
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let bytes = fs::read(path)?;
        Self::decode(&bytes)
    }
}

/// Resolve the per-user session snapshot file path paired with `socket_path`.
pub fn session_path_for_socket(socket_path: &Path) -> PathBuf {
    socket_path.with_extension("session")
}

fn write_bool(out: &mut Vec<u8>, val: bool) {
    out.push(u8::from(val));
}

fn write_u64(out: &mut Vec<u8>, val: u64) {
    out.extend_from_slice(&val.to_le_bytes());
}

fn write_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    write_u64(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    write_bytes(out, s.as_bytes());
}

#[cfg(unix)]
fn write_path(out: &mut Vec<u8>, p: &Path) {
    use std::os::unix::ffi::OsStrExt;
    write_bytes(out, p.as_os_str().as_bytes());
}

#[cfg(not(unix))]
fn write_path(out: &mut Vec<u8>, p: &Path) {
    write_str(out, &p.to_string_lossy());
}

fn read_bool(r: &mut &[u8]) -> io::Result<bool> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b)?;
    Ok(b[0] != 0)
}

fn read_u64(r: &mut &[u8]) -> io::Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

fn read_f32(r: &mut &[u8]) -> io::Result<f32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(f32::from_le_bytes(b))
}

fn read_bytes(r: &mut &[u8]) -> io::Result<Vec<u8>> {
    let len = read_u64(r)? as usize;
    if len > r.len() {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "truncated session field",
        ));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    Ok(buf)
}

fn read_str(r: &mut &[u8]) -> io::Result<String> {
    let bytes = read_bytes(r)?;
    String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

#[cfg(unix)]
fn read_path(r: &mut &[u8]) -> io::Result<PathBuf> {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let bytes = read_bytes(r)?;
    Ok(PathBuf::from(OsString::from_vec(bytes)))
}

#[cfg(not(unix))]
fn read_path(r: &mut &[u8]) -> io::Result<PathBuf> {
    Ok(PathBuf::from(read_str(r)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_session_snapshot_atomic_file_roundtrip() {
        let snap = SessionSnapshot {
            active_buf: 1,
            mode_is_filer: false,
            filer_left_dir: PathBuf::from("/tmp/left dir"),
            filer_right_dir: PathBuf::from("/var/log"),
            font_size: 18.0,
            internal_clipboard: "コピー文字列\n2行目".to_string(),
            buffers: vec![
                SavedBufferState {
                    file_path: Some(PathBuf::from("/home/user/notes.md")),
                    text: "# 見出し\n\n本文テキスト\n".to_string(),
                    dirty: false,
                    cursor_line: 2,
                    cursor_col: 3,
                    scroll_y: 46.0,
                    markdown_view: true,
                },
                SavedBufferState {
                    file_path: None,
                    text: "未保存の無題バッファ".to_string(),
                    dirty: true,
                    cursor_line: 0,
                    cursor_col: 10,
                    scroll_y: 0.0,
                    markdown_view: false,
                },
            ],
        };
        assert!(snap.has_any_dirty_buffer());

        let path = std::env::temp_dir().join(format!(
            "lz-editor-session-test-{}-{}.session",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        snap.save_atomic(&path).unwrap();
        let loaded = SessionSnapshot::load(&path).unwrap();
        assert_eq!(loaded, snap);
        let _ = fs::remove_file(&path);
    }
}
