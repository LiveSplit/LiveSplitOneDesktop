//! Compile the application's About metadata and its target-specific icon assets.

mod about;
mod icon;

use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    about::generate()?;
    icon::generate()
}
