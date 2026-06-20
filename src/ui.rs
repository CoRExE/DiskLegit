use anyhow::{Context, Result};
use inquire::{CustomType, Select, Text};
use crate::drives::{self, DriveInfo};

/// Configuration générée par l'interface utilisateur
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub target_device: String,
    pub num_points: u32,
}

/// Lance le menu interactif pour configurer l'application
pub fn run_interactive_menu() -> Result<AppConfig> {
    println!("=== Bienvenue dans DiskLegit ===");
    println!("L'outil de vérification d'intégrité de stockage non destructif.\n");

    let mut drives_list = drives::list_physical_drives();
    if drives_list.is_empty() {
        tracing::warn!("Aucun disque physique détecté automatiquement.");
        tracing::warn!("Vérifiez que vous avez les droits Administrateur (Windows) ou Root (Linux/macOS).");
    }

    // On ajoute l'option manuelle à la fin
    drives_list.push(DriveInfo {
        display_name: "Saisie manuelle personnalisée...".to_string(),
        path: "manuel".to_string(),
        size_bytes: 0,
    });

    let selected_drive = Select::new("Veuillez sélectionner le périphérique cible :", drives_list)
        .with_help_message("Utilisez les flèches du clavier pour naviguer, et Entrée pour valider.")
        .prompt()
        .context("Annulation ou erreur lors de la sélection du périphérique")?;

    let mut device_path = selected_drive.path.clone();
    let size_bytes = selected_drive.size_bytes;

    if device_path == "manuel" {
        device_path = Text::new("Entrez le chemin complet du périphérique (ex: /dev/sda ou \\\\.\\PhysicalDrive1) :")
            .prompt()
            .context("Annulation de la saisie manuelle")?;
    }

    // Calcul du nombre de points recommandé :
    // On vise environ 4 points par Go (soit ~250 Mo entre chaque point)
    // Avec un minimum de 576 points.
    let size_gb = (size_bytes as f64) / 1_000_000_000.0;
    let computed_points = (size_gb * 4.0) as u32;
    let recommended_points = if computed_points < 576 { 576 } else { computed_points };

    let num_points = CustomType::<u32>::new("Nombre de points de vérification ?")
        .with_default(recommended_points)
        .with_error_message("Veuillez entrer un entier positif valide.")
        .with_help_message(&format!("Valeur recommandée pour ce disque ({} Go) : {}", size_gb.round(), recommended_points))
        .prompt()
        .context("Annulation ou erreur lors de la saisie du nombre de points")?;

    if num_points == 0 {
        anyhow::bail!("Le nombre de points doit être supérieur à 0.");
    }

    Ok(AppConfig {
        target_device: device_path,
        num_points,
    })
}
