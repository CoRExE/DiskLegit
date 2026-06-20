#[derive(Clone, Debug)]
pub struct DriveInfo {
    pub display_name: String,
    pub path: String,
    pub size_bytes: u64,
}

impl std::fmt::Display for DriveInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.display_name)
    }
}

#[cfg(target_os = "windows")]
pub fn list_physical_drives() -> Vec<DriveInfo> {
    use std::process::Command;
    let mut drives = Vec::new();
    
    // Sur Windows, on DOIT cibler les volumes logiques (ex: \\.\D:) au lieu des PhysicalDrives
    // pour que l'OS nous autorise à verrouiller le volume (FSCTL_LOCK_VOLUME) et écrire dessus.
    let output = Command::new("powershell")
        .args(&[
            "-NoProfile", 
            "-Command", 
            "Get-CimInstance Win32_LogicalDisk | Select-Object DeviceID, VolumeName, Size, DriveType | ConvertTo-Csv -NoTypeInformation"
        ])
        .output();
        
    if let Ok(out) = output {
        let stdout = String::from_utf8_lossy(&out.stdout);
        // Format CSV: "DeviceID","VolumeName","Size","DriveType"
        // "C:","Windows","1024000000","3"
        for line in stdout.lines().skip(1) { // Skip header
            let line = line.trim();
            if line.is_empty() { continue; }
            
            // Nettoyage rapide des guillemets
            let parts: Vec<String> = line.split(',')
                .map(|s| s.trim_matches('"').to_string())
                .collect();
                
            if parts.len() >= 4 {
                let device_id = &parts[0]; // ex: "C:"
                let volume_name = &parts[1];
                let size_str = &parts[2];
                let drive_type = &parts[3];
                
                let size_bytes: u64 = size_str.parse().unwrap_or(0);
                if size_bytes == 0 { continue; } // Ignorer les lecteurs vides (CD-ROM sans disque)
                
                let size_gb = size_bytes as f64 / 1_000_000_000.0;
                let path = format!("\\\\.\\{}", device_id);
                
                let location = if drive_type == "2" { "[USB/Amovible]" } else { "[Interne]" };
                let display_name = if volume_name.is_empty() {
                    format!("{} Lecteur {} ({:.1} Go) - {}", location, device_id, size_gb, path)
                } else {
                    format!("{} Lecteur {} '{}' ({:.1} Go) - {}", location, device_id, volume_name, size_gb, path)
                };
                
                drives.push(DriveInfo {
                    display_name,
                    path,
                    size_bytes,
                });
            }
        }
    }
    
    if drives.is_empty() {
        for letter in b'D'..=b'Z' {
            let path = format!("\\\\.\\{}:", letter as char);
            if std::fs::File::open(&path).is_ok() {
                drives.push(DriveInfo {
                    display_name: format!("[Lecteur] {}: - {}", letter as char, path),
                    path: path.clone(),
                    size_bytes: 0,
                });
            }
        }
    }
    drives
}

#[cfg(target_os = "linux")]
pub fn list_physical_drives() -> Vec<DriveInfo> {
    use std::process::Command;
    let mut drives = Vec::new();
    
    // -b pour avoir les bytes, -n pour pas de header
    let output = Command::new("lsblk")
        .args(&["-b", "-d", "-n", "-o", "NAME,MODEL,SIZE,RM"])
        .output();
        
    if let Ok(out) = output {
        let stdout = String::from_utf8_lossy(&out.stdout);
        for line in stdout.lines() {
            let line = line.trim();
            if line.is_empty() { continue; }
            
            let mut parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 3 {
                let rm = parts.pop().unwrap_or("0");
                let size_str = parts.pop().unwrap_or("0");
                let size_bytes: u64 = size_str.parse().unwrap_or(0);
                let size_gb = size_bytes as f64 / 1_000_000_000.0;
                let name = if parts.len() > 1 { parts[1..].join(" ") } else { "Disque Inconnu".to_string() };
                let path = format!("/dev/{}", parts[0]);
                
                let location = if rm == "1" { "[Amovible/USB]" } else { "[Interne]" };
                drives.push(DriveInfo {
                    display_name: format!("{} {} ({:.1} Go) - {}", location, name, size_gb, path),
                    path,
                    size_bytes,
                });
            }
        }
    }
    
    drives
}

#[cfg(target_os = "macos")]
pub fn list_physical_drives() -> Vec<DriveInfo> {
    use std::process::Command;
    let mut drives = Vec::new();
    
    let output = Command::new("diskutil").arg("list").output();
    if let Ok(out) = output {
        let stdout = String::from_utf8_lossy(&out.stdout);
        for line in stdout.lines() {
            if line.starts_with("/dev/disk") {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if let Some(path) = parts.first() {
                    let info_output = Command::new("diskutil").args(&["info", path]).output();
                    if let Ok(info_out) = info_output {
                        let info_str = String::from_utf8_lossy(&info_out.stdout);
                        let mut name = "Disque Inconnu".to_string();
                        let mut size_bytes: u64 = 0;
                        let mut is_external = false;
                        
                        for info_line in info_str.lines() {
                            if info_line.contains("Device / Media Name:") {
                                name = info_line.split(':').nth(1).unwrap_or("").trim().to_string();
                            }
                            if info_line.contains("Disk Size:") {
                                // "Disk Size:                 128.0 GB (128035676160 Bytes) ..."
                                if let Some(bytes_str) = info_line.split('(').nth(1) {
                                    if let Some(num_str) = bytes_str.split(" Bytes").next() {
                                        size_bytes = num_str.parse().unwrap_or(0);
                                    }
                                }
                            }
                            if info_line.contains("Device Location:") && info_line.contains("External") {
                                is_external = true;
                            }
                        }
                        
                        let rdisk_path = path.replace("/dev/disk", "/dev/rdisk");
                        let location = if is_external { "[Externe/USB]" } else { "[Interne]" };
                        let size_gb = size_bytes as f64 / 1_000_000_000.0;
                        
                        drives.push(DriveInfo {
                            display_name: format!("{} {} ({:.1} Go) - {}", location, name, size_gb, rdisk_path),
                            path: rdisk_path,
                            size_bytes,
                        });
                    }
                }
            }
        }
    }
    
    drives
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub fn list_physical_drives() -> Vec<DriveInfo> {
    vec![]
}
