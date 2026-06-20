use std::fs::{File, OpenOptions};
use std::io::{Read, Write, Seek, SeekFrom};
use std::os::windows::fs::OpenOptionsExt;
use anyhow::{Context, Result};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_NO_BUFFERING, FILE_FLAG_WRITE_THROUGH};

use super::{AlignedBuffer, BlockDevice};

pub struct DeviceImpl {
    file: File,
}

impl DeviceImpl {
    pub fn open(path: &str) -> Result<BlockDevice> {
        let mut options = OpenOptions::new();
        options.read(true).write(true);

        // FILE_FLAG_NO_BUFFERING désactive le cache
        // FILE_FLAG_WRITE_THROUGH garantit l'écriture sur le disque
        options.custom_flags(FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH);

        let file = options.open(path)
            .with_context(|| format!("Impossible d'ouvrir le périphérique {}. Vérifiez vos privilèges (Administrateur).", path))?;

        use std::os::windows::io::AsRawHandle;
        let handle = file.as_raw_handle() as isize;
        let mut bytes_returned = 0;

        unsafe {
            // FSCTL_LOCK_VOLUME: Verrouille le volume pour empêcher l'OS d'interférer
            let fsctl_lock_volume = 0x90018;
            windows_sys::Win32::System::IO::DeviceIoControl(
                handle as _,
                fsctl_lock_volume,
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                &mut bytes_returned,
                std::ptr::null_mut(),
            );

            // FSCTL_DISMOUNT_VOLUME: Démonte le volume (fortement recommandé avant écriture brute)
            let fsctl_dismount_volume = 0x90020;
            windows_sys::Win32::System::IO::DeviceIoControl(
                handle as _,
                fsctl_dismount_volume,
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                &mut bytes_returned,
                std::ptr::null_mut(),
            );
        }

        let device = Self { file };
        let sector_size = 4096; // Sur Windows, NO_BUFFERING exige des accès alignés sur la taille des secteurs du disque.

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
        // Sur Windows, demander les metadata d'un lecteur physique renvoie ERROR_INVALID_FUNCTION.
        // On ne propage donc pas l'erreur, on tente juste pour les fichiers normaux.
        if let Ok(meta) = self.file.metadata() {
            if meta.is_file() {
                return Ok(meta.len());
            }
        }

        use std::os::windows::io::AsRawHandle;
        let handle = self.file.as_raw_handle() as isize;

        let mut length: i64 = 0;
        let mut bytes_returned: u32 = 0;

        unsafe {
            let res = windows_sys::Win32::System::IO::DeviceIoControl(
                handle as _,
                windows_sys::Win32::System::Ioctl::IOCTL_DISK_GET_LENGTH_INFO,
                std::ptr::null(),
                0,
                &mut length as *mut _ as *mut _,
                std::mem::size_of::<i64>() as u32,
                &mut bytes_returned,
                std::ptr::null_mut(),
            );

            if res != 0 {
                return Ok(length as u64);
            } else {
                let err = std::io::Error::last_os_error();
                anyhow::bail!("Échec de DeviceIoControl (IOCTL_DISK_GET_LENGTH_INFO): {}", err);
            }
        }
    }
}
