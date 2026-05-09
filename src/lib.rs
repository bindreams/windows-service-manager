pub mod cli;
pub mod config;
pub mod index;

#[cfg(test)]
fn main() {
    skuld::run_all();
}
