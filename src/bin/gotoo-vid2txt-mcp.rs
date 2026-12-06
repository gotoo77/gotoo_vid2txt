#[cfg(target_os = "linux")]
#[tokio::main]
async fn main() {
    use clap::Parser;
    use gotoo_vid2txt::mcp::{Server, Settings};
    use rmcp::{
        transport::{async_rw::AsyncRwTransport, stdio_pipes},
        ServiceExt,
    };
    let (read, write) = stdio_pipes();
    let transport = AsyncRwTransport::new(read, write).with_max_line_length(16 * 1024);
    let service = Server::new(Settings::parse()).serve(transport).await;
    match service {
        Ok(service) => {
            let _ = service.waiting().await;
        }
        Err(_) => {
            eprintln!("MCP initialization failed");
            std::process::exit(1);
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("gotoo-vid2txt-mcp v0.1 requires Linux/WSL; the existing CLI supports this platform");
    std::process::exit(1);
}
