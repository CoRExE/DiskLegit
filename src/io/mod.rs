use std::alloc::{alloc, dealloc, Layout};
use std::ptr::NonNull;
use anyhow::Result;

#[cfg(unix)]
mod sys_unix;
#[cfg(unix)]
use sys_unix::DeviceImpl;

#[cfg(windows)]
mod sys_windows;
#[cfg(windows)]
use sys_windows::DeviceImpl;

/// Un tampon mémoire aligné, requis pour le Direct I/O.
pub struct AlignedBuffer {
    ptr: NonNull<u8>,
    layout: Layout,
}

impl AlignedBuffer {
    pub fn new(size: usize, align: usize) -> Self {
        assert!(align.is_power_of_two(), "L'alignement doit être une puissance de 2");
        let layout = Layout::from_size_align(size, align).expect("Layout invalide");
        let ptr = unsafe { alloc(layout) };
        let ptr = NonNull::new(ptr).expect("Échec d'allocation mémoire pour AlignedBuffer");
        
        // Initialiser à 0 par sécurité
        unsafe {
            std::ptr::write_bytes(ptr.as_ptr(), 0, layout.size());
        }

        Self { ptr, layout }
    }

    pub fn as_slice(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.layout.size()) }
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.layout.size()) }
    }
}

impl Drop for AlignedBuffer {
    fn drop(&mut self) {
        unsafe {
            dealloc(self.ptr.as_ptr(), self.layout);
        }
    }
}

unsafe impl Send for AlignedBuffer {}
unsafe impl Sync for AlignedBuffer {}

/// Représente un périphérique bloc physique (disque).
pub struct BlockDevice {
    inner: DeviceImpl,
    pub sector_size: usize,
}

impl BlockDevice {
    /// Ouvre le périphérique de manière exclusive et sans cache OS.
    pub fn open(path: &str) -> Result<Self> {
        DeviceImpl::open(path)
    }

    /// Lit un secteur dans le tampon aligné.
    pub fn read_sector(&mut self, offset: u64, buffer: &mut AlignedBuffer) -> Result<()> {
        if buffer.as_slice().len() % self.sector_size != 0 {
            anyhow::bail!("La taille du buffer n'est pas un multiple de la taille du secteur.");
        }
        self.inner.read_sector(offset, buffer)
    }

    /// Écrit le contenu du tampon aligné dans le secteur.
    pub fn write_sector(&mut self, offset: u64, buffer: &AlignedBuffer) -> Result<()> {
        if buffer.as_slice().len() % self.sector_size != 0 {
            anyhow::bail!("La taille du buffer n'est pas un multiple de la taille du secteur.");
        }
        self.inner.write_sector(offset, buffer)
    }

    /// Retourne la taille totale du périphérique en octets.
    pub fn size(&self) -> Result<u64> {
        self.inner.size()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use tempfile::NamedTempFile;

    #[test]
    fn test_aligned_buffer() {
        let mut buf = AlignedBuffer::new(4096, 4096);
        assert_eq!(buf.as_slice().len(), 4096);
        assert_eq!((buf.as_slice().as_ptr() as usize) % 4096, 0);

        buf.as_mut_slice()[0] = 42;
        assert_eq!(buf.as_slice()[0], 42);
    }

    #[test]
    fn test_block_device_read_write() {
        // Warning: Direct I/O on regular files might fail depending on the filesystem (e.g. tmpfs)
        // So we only run this test on Windows or ignore errors related to O_DIRECT not supported
        let temp_file = NamedTempFile::new().unwrap();
        let path = temp_file.path().to_str().unwrap();

        // Write some dummy data first
        std::fs::write(path, vec![0u8; 8192]).unwrap();

        match BlockDevice::open(path) {
            Ok(mut device) => {
                let mut buf = AlignedBuffer::new(4096, 4096);
                buf.as_mut_slice()[0] = 99;
                
                // Write aligned
                device.write_sector(0, &buf).unwrap();

                // Read aligned
                let mut read_buf = AlignedBuffer::new(4096, 4096);
                device.read_sector(0, &mut read_buf).unwrap();

                assert_eq!(read_buf.as_slice()[0], 99);
            }
            Err(e) => {
                println!("Skipping Direct I/O test due to fs/OS limitations: {}", e);
            }
        }
    }
}
