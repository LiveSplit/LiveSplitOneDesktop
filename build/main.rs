//! Generate application icon assets for the target platform.

mod icon;

use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    icon::generate()
}
