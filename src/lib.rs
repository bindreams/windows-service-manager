pub mod cli;
pub mod config;
pub mod index;
pub mod log;
pub mod service;

#[cfg(test)]
fn main() {
    skuld::run_all();
}
