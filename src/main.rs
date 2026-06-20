mod ui;
mod io;
mod drives;
mod checker;

use anyhow::Result;
use tracing::{info, warn, error, Level};
use tracing_subscriber::FmtSubscriber;

fn main() -> Result<()> {
    // Initialisation du système de log (tracing)
    let subscriber = FmtSubscriber::builder()
        .with_max_level(Level::INFO)
        .with_target(false)
        .without_time()
        .finish();

    tracing::subscriber::set_global_default(subscriber)
        .expect("Échec de l'initialisation du logger");

    // Avertissement de sécurité
    println!("=== AVERTISSEMENT DE SÉCURITÉ ===");
    println!("Ce programme écrit directement sur le périphérique sélectionné.");
    println!("Bien que les données originales soient sauvegardées et restaurées immédiatement,");
    println!("une coupure d'alimentation inopinée pendant le processus PEUT entraîner");
    println!("la corruption d'un bloc de données (4Ko).");
    println!("Assurez-vous de ne cibler que des disques de test, ou acceptez ce risque minime.");
    println!("=================================\n");

    let config = ui::run_interactive_menu()?;

    println!("\nConfiguration finale :");
    println!("- Périphérique : {}", config.target_device);
    println!("- Points à vérifier : {}", config.num_points);

    info!("Ouverture du périphérique (désactivation du cache OS)...");
    let mut device = match io::BlockDevice::open(&config.target_device) {
        Ok(dev) => dev,
        Err(e) => {
            error!("Erreur lors de l'ouverture du périphérique : {:#}", e);
            return Err(e);
        }
    };

    let size_bytes = device.size().unwrap_or(0);
    let size_gb = size_bytes as f64 / 1_000_000_000.0;
    info!("Capacité détectée : {:.2} Go", size_gb);

    info!("Début du traitement de Spot-Checking...");
    let report = checker::run_spot_check(&mut device, config.num_points)?;

    println!("\n=== RAPPORT D'ANALYSE ===");
    println!("Points vérifiés avec succès : {} / {}", report.successful_points, report.total_points);
    println!("Points falsifiés (Spoofing) : {}", report.failed_points);
    println!("Erreurs de lecture/écriture : {}", report.error_points);

    if report.failed_points > 0 {
        let true_cap_gb = report.true_capacity as f64 / 1_000_000_000.0;
        warn!("🚨 ALERTE : Ce périphérique ment sur sa capacité ! Il s'agit probablement d'un faux composant (Spoofed Capacity).");
        warn!("💥 CAPACITÉ RÉELLE ESTIMÉE : {:.2} Go", true_cap_gb);
    } else if report.error_points > 0 {
        warn!("⚠️ L'analyse est incomplète à cause d'erreurs d'entrée/sortie matérielles.");
    } else {
        info!("✅ Le périphérique est LÉGITIME. Toute la capacité annoncée est physiquement présente et fonctionnelle.");
    }

    Ok(())
}
