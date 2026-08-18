fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    true_strike::logging::init()?;
    Ok(())
}
