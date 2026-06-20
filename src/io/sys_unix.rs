use std::fs::{File, OpenOptions};
use std::io::{Read, Write, Seek, SeekFrom};
use anyhow::{Context, Result};

#[cfg(target_os = "linux")]
use std::os::unix::fs::OpenOptionsExt;

#[cfg(target_os = "macos")]
use std::os::fd::AsRawFd;

use super::{AlignedBuffer, BlockDevice};

pub struct DeviceImpl {
    file: File,
}

impl DeviceImpl {
    pub fn open(path: &str) -> Result<BlockDevice> {
        let mut options = OpenOptions::new();
        options.read(true).write(true);

        #[cfg(target_os = "linux")]
        {
            // O_DIRECT désactive le cache page, O_SYNC garantit l'écriture physique
            options.custom_flags(libc::O_DIRECT | libc::O_SYNC);
        }

        let file = match options.open(path) {
            Ok(f) => f,
            Err(e) if e.raw_os_error() == Some(16) => { // EBUSY = 16 (Resource busy)
                #[cfg(target_os = "macos")]
                {
                    tracing::warn!("Le périphérique est monté par macOS (Resource busy). Tentative de démontage automatique...");
                    // diskutil utilise /dev/diskX, pas /dev/rdiskX
                    let base_path = path.replace("rdisk", "disk");
                    let status = std::process::Command::new("diskutil")
                        .args(&["unmountDisk", &base_path])
                        .status()
                        .context("Échec de l'exécution de diskutil")?;

                    if status.success() {
                        tracing::info!("Démontage réussi. Réouverture...");
                        options.open(path).with_context(|| format!("Impossible d'ouvrir {} même après démontage.", path))?
                    } else {
                        return Err(e).context(format!("Impossible de démonter {}. Démontez-le manuellement avec l'Utilitaire de Disque.", base_path));
                    }
                }
                #[cfg(not(target_os = "macos"))]
                {
                    return Err(e).context("Le périphérique est verrouillé par l'OS (Resource busy). Démontez-le d'abord.");
                }
            }
            Err(e) => return Err(e).with_context(|| format!("Impossible d'ouvrir le périphérique {}. Vérifiez vos privilèges (sudo).", path)),
        };

        #[cfg(target_os = "macos")]
        {
            let fd = file.as_raw_fd();
            // Sur macOS, on utilise F_NOCACHE pour désactiver le cache
            let res = unsafe { libc::fcntl(fd, libc::F_NOCACHE, 1) };
            if res == -1 {
                return Err(std::io::Error::last_os_error()).context("Impossible d'activer F_NOCACHE sur macOS");
            }
        }

        let device = Self { file };
        
        let sector_size = 4096; // 4K par défaut pour la compatibilité Direct I/O moderne

        Ok(BlockDevice {
            inner: device,
            sector_size,
        })
    }

    pub fn read_sector(&mut self, offset: u64, buffer: &mut AlignedBuffer) -> Result<()> {
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.read_exact(buffer.as_mut_slice())?;
        Ok(())
    }

    pub fn write_sector(&mut self, offset: u64, buffer: &AlignedBuffer) -> Result<()> {
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.write_all(buffer.as_slice())?;
        Ok(())
    }

    pub fn size(&self) -> Result<u64> {
        let meta = self.file.metadata()?;
        if meta.is_file() {
            return Ok(meta.len());
        }

        #[cfg(target_os = "macos")]
        {
            use std::os::fd::AsRawFd;
            let fd = self.file.as_raw_fd();
            let mut block_size: u32 = 0;
            let mut block_count: u64 = 0;
            // DKIOCGETBLOCKSIZE = 0x40046418
            // DKIOCGETBLOCKCOUNT = 0x40086419
            let res_size = unsafe { libc::ioctl(fd, 0x40046418, &mut block_size) };
            let res_count = unsafe { libc::ioctl(fd, 0x40086419, &mut block_count) };
            if res_size == 0 && res_count == 0 {
                return Ok(block_count * (block_size as u64));
            }
        }

        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            let fd = self.file.as_raw_fd();
            let mut size: u64 = 0;
            // BLKGETSIZE64
            let res = unsafe { libc::ioctl(fd, 0x80081272, &mut size) };
            if res == 0 {
                return Ok(size);
            }
        }

        let mut cloned = self.file.try_clone()?;
        let size = cloned.seek(SeekFrom::End(0))?;
        Ok(size)
    }
}
