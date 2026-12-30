use flate2::read::GzDecoder;
use futures_util::StreamExt;
use serde_json::Value;
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tar::Archive;

#[derive(Clone, Default)]
pub struct DownloadStatus {
    pub active: bool,
    pub progress: f32,
    pub message: String,
    pub error: Option<String>,
}

pub fn app_data_dir() -> PathBuf {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".opencode-local-bridge")
}

pub fn managed_opencode_path() -> PathBuf {
    let bin_name = if cfg!(target_os = "windows") {
        "opencode.exe"
    } else {
        "opencode"
    };
    app_data_dir().join("bin").join(bin_name)
}

pub fn detect_platform_target() -> (&'static str, &'static str) {
    if cfg!(target_os = "windows") {
        ("windows-x64", "opencode.exe")
    } else if cfg!(target_os = "macos") && cfg!(target_arch = "aarch64") {
        ("darwin-arm64", "opencode")
    } else if cfg!(target_os = "macos") && cfg!(target_arch = "x86_64") {
        ("darwin-x64", "opencode")
    } else if cfg!(target_arch = "aarch64") {
        ("linux-arm64", "opencode")
    } else {
        ("linux-x64", "opencode")
    }
}

pub fn find_existing_opencode() -> Option<PathBuf> {
    // 1. Ưu tiên bản managed do app tự tải về
    let managed = managed_opencode_path();
    if managed.is_file() {
        return Some(managed);
    }

    // 2. Bản đóng gói cạnh file thực thi (nếu có)
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidates: &[&str] = if cfg!(target_os = "windows") {
                &["opencode.exe", "opencode-x64.exe"]
            } else if cfg!(target_arch = "aarch64") {
                &["opencode-arm64", "opencode"]
            } else {
                &["opencode-x64", "opencode"]
            };
            for name in candidates {
                let p = dir.join(name);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }

    // 3. Bản người dùng đã cài sẵn trong hệ thống (~/.opencode/bin hoặc brew)
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    let sys_candidates: Vec<PathBuf> = if cfg!(target_os = "windows") {
        vec![PathBuf::from(format!(
            "{home}\\.opencode\\bin\\opencode.exe"
        ))]
    } else {
        vec![
            PathBuf::from(format!("{home}/.opencode/bin/opencode")),
            PathBuf::from("/opt/homebrew/bin/opencode"),
            PathBuf::from("/usr/local/bin/opencode"),
            PathBuf::from(format!("{home}/.local/bin/opencode")),
        ]
    };

    for p in sys_candidates {
        if p.is_file() {
            return Some(p);
        }
    }

    None
}

pub async fn download_and_install_opencode(
    status: Arc<Mutex<DownloadStatus>>,
) -> Result<(PathBuf, String), String> {
    let (target, bin_name) = detect_platform_target();

    {
        let mut s = status.lock().unwrap();
        s.active = true;
        s.progress = 0.02;
        s.error = None;
        s.message = format!("Đang kiểm tra phiên bản OpenCode mới nhất ({target})...");
    }

    let client = reqwest::Client::builder()
        .user_agent("OpenCode-Local-Bridge/0.7")
        .build()
        .map_err(|e| format!("Lỗi khởi tạo HTTP client: {e}"))?;

    // 1. Lấy phiên bản mới nhất từ OpenCode API (fallback 2.7.0)
    let (version, scope) = match client
        .get("https://opencode.ai/update/api/latest/cli/npm")
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(text) = resp.text().await {
                if let Ok(v) = serde_json::from_str::<Value>(&text) {
                    let ver = v
                        .get("version")
                        .and_then(|x| x.as_str())
                        .unwrap_or("2.7.0")
                        .to_string();
                    let pkg = v
                        .get("package")
                        .and_then(|x| x.as_str())
                        .unwrap_or("@opencode/cli");
                    let sc = pkg.strip_suffix("/cli").unwrap_or("@opencode").to_string();
                    (ver, sc)
                } else {
                    ("2.7.0".to_string(), "@opencode".to_string())
                }
            } else {
                ("2.7.0".to_string(), "@opencode".to_string())
            }
        }
        _ => ("2.7.0".to_string(), "@opencode".to_string()),
    };

    let tar_url =
        format!("https://registry.npmjs.org/{scope}/cli-{target}/-/cli-{target}-{version}.tgz");

    {
        let mut s = status.lock().unwrap();
        s.progress = 0.05;
        s.message = format!("Đang tải OpenCode Engine v{version} ({target})...");
    }

    let resp = client
        .get(&tar_url)
        .send()
        .await
        .map_err(|e| format!("Không tải được OpenCode từ {tar_url}: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Server trả về lỗi {} khi tải {tar_url}",
            resp.status()
        ));
    }

    let total_size = resp.content_length().unwrap_or(0);
    let bin_dir = app_data_dir().join("bin");
    fs::create_dir_all(&bin_dir)
        .map_err(|e| format!("Không tạo được thư mục {:?}: {e}", bin_dir))?;

    let tmp_tgz = bin_dir.join("opencode_download.tgz");
    let mut file = fs::File::create(&tmp_tgz)
        .map_err(|e| format!("Không tạo được file tạm {:?}: {e}", tmp_tgz))?;

    let mut downloaded: u64 = 0;
    let mut stream = resp.bytes_stream();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| format!("Lỗi khi tải stream: {e}"))?;
        file.write_all(&chunk)
            .map_err(|e| format!("Lỗi ghi file tạm: {e}"))?;
        downloaded += chunk.len() as u64;

        let mut s = status.lock().unwrap();
        if total_size > 0 {
            let ratio = (downloaded as f32 / total_size as f32).clamp(0.0, 1.0);
            s.progress = 0.05 + ratio * 0.80;
            s.message = format!(
                "Đang tải OpenCode v{version} ({target}): {:.1} / {:.1} MB",
                downloaded as f64 / 1_048_576.0,
                total_size as f64 / 1_048_576.0
            );
        } else {
            s.progress = 0.45;
            s.message = format!(
                "Đang tải OpenCode v{version} ({target}): {:.1} MB",
                downloaded as f64 / 1_048_576.0
            );
        }
    }
    drop(file);

    {
        let mut s = status.lock().unwrap();
        s.progress = 0.88;
        s.message = format!("Đang giải nén OpenCode Engine v{version}...");
    }

    let dest_path = managed_opencode_path();
    let tgz_for_extract = tmp_tgz.clone();
    let dest_for_extract = dest_path.clone();
    let target_bin_name = bin_name.to_string();

    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let tgz_file =
            fs::File::open(&tgz_for_extract).map_err(|e| format!("Không mở được file tgz: {e}"))?;
        let gz = GzDecoder::new(tgz_file);
        let mut archive = Archive::new(gz);

        let tmp_bin = dest_for_extract.with_extension("tmp");
        let mut found = false;

        for entry_res in archive
            .entries()
            .map_err(|e| format!("Lỗi đọc tar archive: {e}"))?
        {
            let mut entry = entry_res.map_err(|e| format!("Lỗi entry tar: {e}"))?;
            let path = entry
                .path()
                .map_err(|e| format!("Lỗi đường dẫn tar: {e}"))?;
            let matches = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n == target_bin_name)
                .unwrap_or(false);

            if matches {
                entry
                    .unpack(&tmp_bin)
                    .map_err(|e| format!("Không giải nén được {target_bin_name}: {e}"))?;
                found = true;
                break;
            }
        }

        let _ = fs::remove_file(&tgz_for_extract);

        if !found {
            return Err(format!(
                "Không tìm thấy '{target_bin_name}' bên trong gói tải về."
            ));
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&tmp_bin)
                .map_err(|e| format!("Lỗi metadata: {e}"))?
                .permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&tmp_bin, perms)
                .map_err(|e| format!("Không cấp quyền chạy cho opencode: {e}"))?;
        }

        if dest_for_extract.exists() {
            let _ = fs::remove_file(&dest_for_extract);
        }
        fs::rename(&tmp_bin, &dest_for_extract).map_err(|e| {
            format!(
                "Không di chuyển được binary vào {:?}: {e}",
                dest_for_extract
            )
        })?;

        Ok(())
    })
    .await
    .map_err(|e| format!("Lỗi tác vụ giải nén: {e}"))??;

    {
        let mut s = status.lock().unwrap();
        s.active = false;
        s.progress = 1.0;
        s.error = None;
        s.message = format!("✓ Đã cài xong OpenCode Engine v{version} ({target})!");
    }

    Ok((dest_path, version))
}
