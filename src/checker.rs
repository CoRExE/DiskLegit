use crate::io::{AlignedBuffer, BlockDevice};
use anyhow::Result;
use fastrand::Rng;
use indicatif::{ProgressBar, ProgressStyle};

pub struct Report {
    pub total_points: u32,
    pub successful_points: u32,
    pub failed_points: u32,
    pub error_points: u32,
    pub true_capacity: u64, // Capacité réelle estimée en octets
}

pub fn run_spot_check(device: &mut BlockDevice, num_points: u32) -> Result<Report> {
    let capacity = device.size()?;
    let sector_size = device.sector_size as u64;

    if capacity == 0 {
        anyhow::bail!("La capacité du disque lue est de 0 octet.");
    }

    let mut report = Report {
        total_points: num_points,
        successful_points: 0,
        failed_points: 0,
        error_points: 0,
        true_capacity: capacity, // Par défaut, on suppose qu'il dit vrai
    };

    let step = capacity / (num_points as u64);
    let mut rng = Rng::with_seed(1337);

    struct TestPoint {
        offset: u64,
        original_buf: AlignedBuffer,
        random_buf: AlignedBuffer,
        io_error: bool,
    }

    let mut points = Vec::with_capacity(num_points as usize);

    // 3 phases : Écriture de tout, Vérification de tout, Restauration de tout.
    // Cela permet de s'assurer qu'une clé falsifiée qui réécrit en boucle 
    // aura bien écrasé les premiers secteurs avant qu'on ne les relise !
    let pb = ProgressBar::new(num_points as u64 * 3);
    pb.set_style(ProgressStyle::default_bar()
        .template("[{elapsed_precise}] {bar:40.cyan/blue} {pos:>7}/{len:7} {msg}")
        .unwrap()
        .progress_chars("##-"));
    
    // --- PHASE 1 : LECTURE ET INJECTION ---
    pb.set_message("Phase 1/3 : Sauvegarde et injection...");
    for i in 0..num_points {
        let mut offset = (i as u64) * step;
        offset -= offset % sector_size;

        if offset + sector_size > capacity {
            continue;
        }

        let mut original_buf = AlignedBuffer::new(sector_size as usize, sector_size as usize);
        let mut random_buf = AlignedBuffer::new(sector_size as usize, sector_size as usize);

        let random_slice = random_buf.as_mut_slice();
        for chunk in random_slice.chunks_exact_mut(8) {
            let val = rng.u64(..);
            chunk.copy_from_slice(&val.to_ne_bytes());
        }

        let mut io_error = false;
        
        // Lire original
        if device.read_sector(offset, &mut original_buf).is_err() {
            io_error = true;
            report.error_points += 1;
        } else {
            // Écrire aléatoire
            if device.write_sector(offset, &random_buf).is_err() {
                io_error = true;
                report.error_points += 1;
            }
        }

        points.push(TestPoint {
            offset,
            original_buf,
            random_buf,
            io_error,
        });

        pb.inc(1);
    }

    // --- PHASE 2 : VÉRIFICATION ---
    pb.set_message("Phase 2/3 : Vérification de la capacité...");
    for point in points.iter_mut() {
        if point.io_error {
            pb.inc(1);
            continue;
        }

        let mut readback_buf = AlignedBuffer::new(sector_size as usize, sector_size as usize);
        if device.read_sector(point.offset, &mut readback_buf).is_err() {
            point.io_error = true;
            report.error_points += 1;
            pb.inc(1);
            continue;
        }

        if point.random_buf.as_slice() == readback_buf.as_slice() {
            report.successful_points += 1;
        } else {
            report.failed_points += 1;
        }
        
        pb.inc(1);
    }

    // --- PHASE 3 : RESTAURATION (CRITIQUE) ---
    pb.set_message("Phase 3/3 : Restauration des données (CRITIQUE)...");
    for point in points.iter() {
        // On restaure toujours si on a pu lire l'original (même si l'écriture random a planté)
        if !point.io_error {
            if device.write_sector(point.offset, &point.original_buf).is_err() {
                tracing::error!("ALERTE: Impossible de restaurer le bloc à l'offset {}.", point.offset);
            }
        }
        pb.inc(1);
    }

    pb.finish_with_message("Analyse terminée !");

    // Calcul de la capacité réelle
    // La capacité réelle correspond au nombre de points qui ont survécu à la passe totale
    // multiplié par l'espace entre deux points (le 'step').
    if report.failed_points > 0 {
        report.true_capacity = (report.successful_points as u64) * step;
    }

    Ok(report)
}
