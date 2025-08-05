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
    let user = env::var("POSTGRES_USER").unwrap_or("postgres".to_string());
    let password = env::var("POSTGRES_PASSWORD").unwrap_or("postgres".to_string());
    let db = env::var("POSTGRES_DB").unwrap_or("postgres".to_string());
    let port = env::var("POSTGRES_PORT").unwrap_or("5432".to_string());
    let port = port.parse::<u16>().unwrap();

    let image_tag = "17.5-alpine".to_string();
    let container = GenericImage::new(&image, &image_tag)
        .with_exposed_port(port.tcp())
        .with_wait_for(WaitFor::message_on_stdout(
            "database system is ready to accept connections",
        ))
        .with_env_var("POSTGRES_USER", &user)
        .with_env_var("POSTGRES_PASSWORD", &password)
        .with_env_var("POSTGRES_DB", &db)
        .start()
        .await
        .unwrap();

    let host_port = container.get_host_port_ipv4(port).await.unwrap();
    // Additional wait for the port to be truly ready
    wait_for_port(host_port).await;

    let connection_string = format!(
        "host=localhost port={} user={} password={} dbname={}",
        host_port, user, password, db
    );
    // let (client, connection) = tokio_postgres::connect(&connection_string, NoTls)
    //     .await
    //     .unwrap();

    let (client, connection) = match tokio_postgres::connect(&connection_string, NoTls).await {
        Ok((client, connection)) => (client, connection),
        Err(e) => {
            eprintln!("Initial connection failed: {}", e);
            // Wait a bit and try again
            sleep(Duration::from_secs(1)).await;
            tokio_postgres::connect(&connection_string, NoTls)
                .await
                .expect("Failed to connect to PostgreSQL after retry")
        }
    };

    tokio::spawn(async move {
        if let Err(e) = connection.await {
            eprintln!("connection error: {}", e);
        }
    });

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

async fn wait_for_port(port: u16) {
    let mut attempts = 0;
    let max_attempts = 10;

    while attempts < max_attempts {
        if TcpStream::connect(format!("localhost:{}", port))
            .await
            .is_ok()
        {
            return;
        }
        sleep(Duration::from_millis(500)).await;
        attempts += 1;
    }
    panic!(
        "Port {} didn't become available after {} attempts",
        port, max_attempts
    );
}
