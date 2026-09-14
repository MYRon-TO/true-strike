fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Validation deliberately precedes logging and all future GUI/hardware composition.
    let config = true_strike::config::AppConfig::fixed();
    config.validate()?;
    true_strike::logging::init()?;
    true_strike::bootstrap::run_gui(config)?;
    Ok(())
}
