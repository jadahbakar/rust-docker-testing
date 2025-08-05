use dotenv::dotenv;
use std::{env, time::Duration};
use testcontainers::{
    GenericImage, Image, ImageExt,
    core::{IntoContainerPort, WaitFor},
    runners::AsyncRunner,
};
use tokio::{net::TcpStream, time::sleep};
use tokio_postgres::{Client, NoTls};

#[tokio::test]
async fn test_postgres() {
    dotenv().ok();

    let image = env::var("POSTGRES_IMAGE").unwrap_or("postgres".to_string());
    let user = env::var("POSTGRES_USER").unwrap_or("test".to_string());
    let password = env::var("POSTGRES_PASSWORD").unwrap_or("test".to_string());
    let db = env::var("POSTGRES_DB").unwrap_or("test".to_string());
    let port = env::var("POSTGRES_PORT").unwrap_or("5432".to_string());
    let port = port.parse::<u16>().unwrap();

    let image_tag = "15-alpine".to_string();
    let container = GenericImage::new(&image, &image_tag)
        .with_exposed_port(port.tcp())
        .with_wait_for(WaitFor::message_on_stdout(
            "database system is ready to accept connections",
        ))
        .with_env_var("POSTGRES_USER", &user)
        .with_env_var("POSTGRES_PASSWORD", &password)
        .with_env_var("POSTGRES_DB", &db)
        .with_env_var("POSTGRES_HOST_AUTH_METHOD", "trust")
        .with_env_var("PGDATA", "/var/lib/postgresql/data/pgdata")
        .start()
        .await
        .unwrap();

    println!("Container ID: {}", container.id());

    let host_port = container.get_host_port_ipv4(port).await.unwrap();
    // Additional wait for the port to be truly ready
    let client = wait_for_db_ready(host_port, &user, &password, &db).await;

    // let connection_string = format!(
    //     "host=localhost port={} user={} password={} dbname={}",
    //     host_port, user, password, db
    // );

    tokio::time::sleep(Duration::from_secs(5)).await;
    test_db_connection(client).await;
}

async fn test_db_connection(client: Client) {
    // Create a test table
    client
        .execute(
            "CREATE TABLE IF NOT EXISTS test (id SERIAL PRIMARY KEY, name VARCHAR(255))",
            &[],
        )
        .await
        .unwrap();

    // Insert some data
    client
        .execute("INSERT INTO test (name) VALUES ($1)", &[&"test_value"])
        .await
        .unwrap();

    // Query the data
    let rows = client
        .query("SELECT id, name FROM test", &[])
        .await
        .unwrap();

    assert_eq!(rows.len(), 1);
    let name: &str = rows[0].get(1);
    assert_eq!(name, "test_value");
}

async fn wait_for_db_ready(port: u16, user: &str, password: &str, db: &str) -> Client {
    let connection_string = format!(
        "host=localhost port={} user={} password={} dbname={}",
        port, user, password, db
    );

    let mut attempts = 0;
    let max_attempts = 10;
    let delay = Duration::from_secs(1);

    loop {
        match tokio_postgres::connect(&connection_string, NoTls).await {
            Ok((client, connection)) => {
                // Spawn the connection in the background
                tokio::spawn(async move {
                    if let Err(e) = connection.await {
                        eprintln!("connection error: {}", e);
                    }
                });
                return client;
            }
            Err(e) if attempts < max_attempts => {
                eprintln!(
                    "Connection attempt {} failed: {}. Retrying...",
                    attempts + 1,
                    e
                );
                attempts += 1;
                sleep(delay).await;

                // Additional check for port availability
                if TcpStream::connect(format!("localhost:{}", port))
                    .await
                    .is_err()
                {
                    eprintln!("Port not yet available, waiting...");
                    sleep(delay).await;
                    continue;
                }
            }
            Err(e) => {
                panic!(
                    "Failed to connect to PostgreSQL after {} attempts: {}",
                    max_attempts, e
                );
            }
        }
    }
}
