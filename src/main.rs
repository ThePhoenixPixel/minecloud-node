use crate::cloud::Cloud;

pub mod api;
pub mod cloud;
pub mod config;
pub mod database;
pub mod language;
pub mod manager;
pub mod node;
pub mod types;
pub mod utils;
mod terminal;


const VERSION: &str = "0.1";

#[tokio::main]
async fn main() {
    println!("Start MineCloud...");

    // Cloud start
    match Cloud::enable(VERSION).await {
        Ok(_) => (),
        Err(e) => log_error!("Cant Start Cloud {}", e),
    }

    println!("MineCloud Stop");
    println!("Goodbye");
}
