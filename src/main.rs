fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Validation deliberately precedes logging and all future GUI/hardware composition.
    true_strike::config::AppConfig::fixed().validate()?;
    true_strike::logging::init()?;
    Ok(())
}
