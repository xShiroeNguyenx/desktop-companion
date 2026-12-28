// File riêng tư mã hoá trên đĩa: trí nhớ (memory_store.rs) và lịch sử chat (store.rs).
// PLAN.md 22.3.
//
// AES-256-GCM, khoá ngẫu nhiên 32 byte nằm trong két hệ điều hành (secrets.rs), không
// nằm cạnh file. Một đường code cho Windows và macOS, nên test trên máy nào cũng kiểm
// được cả hai.
//
// Ba kiểu "không đọc được" phải tách nhau, lẫn vào nhau là mất dữ liệu:
// - Missing: chưa có file → bắt đầu trống.
// - Locked : két không trả lời (bị từ chối, đang khoá) → file vẫn tốt, KHÔNG ghi đè.
// - Broken : file hỏng, hoặc két không còn khoá (chép từ máy khác sang) → đã cất sang
//            bên thành `<tên>.bad`, bắt đầu trống.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};

#[cfg(not(test))]
use crate::secrets::OsVault;
use crate::secrets::Vault;

const MAGIC: &[u8; 4] = b"DCS1";
const KEY_LEN: usize = 32;
/// Tên mục khoá trong két.
const KEY_NAME: &str = "private_files_key";

pub type Key = [u8; KEY_LEN];

#[derive(Debug, PartialEq)]
pub enum Load {
    Missing,
    Data(Vec<u8>),
    Locked(String),
    Broken,
}

fn cipher(key: &Key) -> Option<LessSafeKey> {
    UnboundKey::new(&AES_256_GCM, key).ok().map(LessSafeKey::new)
}

/// `kind` gắn vào chữ ký: không tráo được file loại này thành loại khác.
pub fn seal(key: &Key, kind: &str, data: &[u8]) -> Option<Vec<u8>> {
    let mut nonce = [0u8; NONCE_LEN];
    SystemRandom::new().fill(&mut nonce).ok()?;
    let mut body = data.to_vec();
    cipher(key)?
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(kind.as_bytes()), &mut body)
        .ok()?;
    let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + body.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&body);
    Some(out)
}

pub fn unseal(key: &Key, kind: &str, raw: &[u8]) -> Option<Vec<u8>> {
    let rest = raw.strip_prefix(MAGIC.as_slice())?;
    if rest.len() < NONCE_LEN {
        return None;
    }
    let (nonce, body) = rest.split_at(NONCE_LEN);
    let mut body = body.to_vec();
    let plain = cipher(key)?
        .open_in_place(Nonce::try_assume_unique_for_key(nonce).ok()?, Aad::from(kind.as_bytes()), &mut body)
        .ok()?;
    Some(plain.to_vec())
}

fn to_hex(key: &Key) -> String {
    key.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(s: &str) -> Option<Key> {
    let s = s.trim();
    if s.len() != KEY_LEN * 2 || !s.is_ascii() {
        return None;
    }
    let mut key = [0u8; KEY_LEN];
    for (i, b) in key.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(key)
}

/// Khoá trong két; `create` = chưa có thì sinh. Ok(None) = két chạy tốt mà không có khoá.
fn key_from(vault: &dyn Vault, create: bool) -> Result<Option<Key>, String> {
    if let Some(key) = vault.get(KEY_NAME)?.as_deref().and_then(from_hex) {
        return Ok(Some(key));
    }
    if !create {
        return Ok(None);
    }
    let mut key = [0u8; KEY_LEN];
    SystemRandom::new().fill(&mut key).map_err(|_| "không sinh được khoá".to_string())?;
    // Két có thể báo thành công mà không giữ: secrets::write đọc lại cho chắc.
    crate::secrets::write(vault, KEY_NAME, &to_hex(&key))?;
    Ok(Some(key))
}

fn side(path: &Path, ext: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(ext);
    path.with_file_name(name)
}

/// Nơi cất file không mở được.
pub fn bad_path(path: &Path) -> PathBuf {
    side(path, ".bad")
}

fn load_with(key: Result<Option<Key>, String>, path: &Path, kind: &str) -> Load {
    let raw = match std::fs::read(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Load::Missing,
        // Đang bị chương trình khác giữ…: file vẫn còn đó, đừng coi là hỏng.
        Err(e) => return Load::Locked(e.to_string()),
    };
    let key = match key {
        Err(e) => return Load::Locked(e),
        Ok(k) => k,
    };
    if let Some(data) = key.and_then(|k| unseal(&k, kind, &raw)) {
        return Load::Data(data);
    }
    match std::fs::rename(path, bad_path(path)) {
        Ok(()) => Load::Broken,
        // Không cất được bản cũ thì coi như khoá, để lần ghi sau không đè lên nó.
        Err(e) => Load::Locked(e.to_string()),
    }
}

/// Ghi file tạm, đọc lại và mở thử, rồi mới thay file thật.
fn save_with(key: &Key, path: &Path, kind: &str, data: &[u8]) -> Result<(), String> {
    let sealed = seal(key, kind, data).ok_or("không mã hoá được")?;
    let tmp = side(path, ".tmp");
    std::fs::write(&tmp, &sealed).map_err(|e| e.to_string())?;
    let back = std::fs::read(&tmp).map_err(|e| e.to_string())?;
    if unseal(key, kind, &back).as_deref() != Some(data) {
        let _ = std::fs::remove_file(&tmp);
        return Err("ghi xong đọc lại không khớp".into());
    }
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

// Hỏi két một lần là đủ: chỉ app này ghi mục đó. Chỉ nhớ khi đã CÓ khoá, để két vừa
// từ chối thì lần sau còn hỏi lại.
static KEY: Mutex<Option<Key>> = Mutex::new(None);

/// Test chạy trọn đường đọc ghi mà không đụng tới két thật của máy.
#[cfg(test)]
fn os_key(_create: bool) -> Result<Option<Key>, String> {
    let mut cached = KEY.lock().unwrap_or_else(|e| e.into_inner());
    if cached.is_none() {
        *cached = key_from(&tests::fake_vault(), true)?;
    }
    Ok(*cached)
}

#[cfg(not(test))]
fn os_key(create: bool) -> Result<Option<Key>, String> {
    let mut cached = KEY.lock().unwrap_or_else(|e| e.into_inner());
    if cached.is_none() {
        *cached = key_from(&OsVault, create)?;
    }
    Ok(*cached)
}

pub fn load(path: &Path, kind: &str) -> Load {
    // Chưa có file thì khỏi hỏi két (macOS có thể bật hộp xin phép).
    if !path.exists() {
        return Load::Missing;
    }
    load_with(os_key(false), path, kind)
}

pub fn save(path: &Path, kind: &str, data: &[u8]) -> Result<(), String> {
    let key = os_key(true)?.ok_or("không có khoá")?;
    save_with(&key, path, kind, data)
}

/// Xoá file cùng bản tạm và bản hỏng đã cất: người dùng bấm xoá là muốn mất hẳn.
pub fn remove(path: &Path) -> Result<(), String> {
    for p in [path.to_path_buf(), side(path, ".tmp"), bad_path(path)] {
        match std::fs::remove_file(&p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::tests::MemVault;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("dc-sealed-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    pub fn fake_vault() -> MemVault {
        MemVault::default()
    }

    fn new_key() -> Key {
        key_from(&MemVault::default(), true).unwrap().unwrap()
    }

    #[test]
    fn round_trip_hides_the_text_and_binds_the_kind() {
        let k = new_key();
        let text = "thích cà phê sữa đá".as_bytes();
        let a = seal(&k, "memory", text).unwrap();
        assert_eq!(unseal(&k, "memory", &a).unwrap(), text);
        assert!(!a.windows(6).any(|w| w == &text[..6]));
        // Mỗi lần ghi một nonce khác.
        assert_ne!(a, seal(&k, "memory", text).unwrap());
        assert!(unseal(&k, "chat", &a).is_none());
        assert!(unseal(&new_key(), "memory", &a).is_none());
        let mut bent = a.clone();
        *bent.last_mut().unwrap() ^= 1;
        assert!(unseal(&k, "memory", &bent).is_none());
        for cut in [0, 3, 4, 10, 16, 20] {
            assert!(unseal(&k, "memory", &a[..cut]).is_none());
        }
    }

    #[test]
    fn key_is_made_once_and_never_when_the_vault_fails() {
        let v = MemVault::default();
        assert_eq!(key_from(&v, false), Ok(None));
        let k = key_from(&v, true).unwrap();
        assert!(k.is_some());
        assert_eq!(key_from(&v, true).unwrap(), k);
        assert_eq!(key_from(&v, false).unwrap(), k);
        assert!(key_from(&MemVault { broken: true, ..Default::default() }, true).is_err());
        assert!(key_from(&MemVault { forgetful: true, ..Default::default() }, true).is_err());
    }

    #[test]
    fn locked_vault_never_touches_the_file() {
        let d = dir("locked");
        let p = d.join("memory.bin");
        let k = new_key();
        save_with(&k, &p, "memory", b"x").unwrap();
        let before = std::fs::read(&p).unwrap();
        assert_eq!(load_with(Err("từ chối".into()), &p, "memory"), Load::Locked("từ chối".into()));
        assert_eq!(std::fs::read(&p).unwrap(), before);
        assert_eq!(load_with(Ok(Some(k)), &p, "memory"), Load::Data(b"x".to_vec()));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn unreadable_file_is_set_aside_not_overwritten() {
        let d = dir("bad");
        let p = d.join("memory.bin");
        let k = new_key();
        assert_eq!(load_with(Ok(Some(k)), &p, "memory"), Load::Missing);
        save_with(&k, &p, "memory", b"x").unwrap();
        // Khoá mất (két trống) hoặc khoá khác: cất bản cũ sang bên.
        assert_eq!(load_with(Ok(None), &p, "memory"), Load::Broken);
        assert!(!p.exists() && bad_path(&p).exists());
        save_with(&k, &p, "memory", b"y").unwrap();
        assert_eq!(load_with(Ok(Some(k)), &p, "memory"), Load::Data(b"y".to_vec()));
        assert_eq!(load_with(Ok(Some(new_key())), &p, "memory"), Load::Broken);
        save_with(&k, &p, "memory", b"z").unwrap();
        remove(&p).unwrap();
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "xoá là mất cả bản tạm và bản hỏng");
        remove(&p).unwrap();
        let _ = std::fs::remove_dir_all(d);
    }
}
