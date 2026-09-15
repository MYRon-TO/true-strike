fn main() {
    if let Err(error) = true_strike_tools::report_check::check_reports() {
        eprintln!("shape qualification failed: {error}");
        std::process::exit(1);
    }
}
