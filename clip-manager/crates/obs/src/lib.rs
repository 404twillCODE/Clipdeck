pub async fn connect(
    host: &str,
    port: u16,
    password: &str,
) -> Result<obws::Client, obws::error::Error> {
    use obws::client::{ConnectConfig, DangerousConnectConfig};
    // The application only uses RPC v1 operations present in OBS 28.
    obws::Client::connect_with_config(ConnectConfig {
        host,
        port,
        password: Some(password),
        event_subscriptions: None,
        broadcast_capacity: 256,
        connect_timeout: std::time::Duration::from_secs(10),
        dangerous: Some(DangerousConnectConfig {
            skip_studio_version_check: true,
            skip_websocket_version_check: true,
        }),
    })
    .await
}
pub async fn reconnect(
    host: &str,
    port: u16,
    password: &str,
    delay: std::time::Duration,
) -> obws::Client {
    loop {
        tokio::time::sleep(delay).await;
        if let Ok(client) = connect(host, port, password).await {
            return client;
        }
    }
}
#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};
    use futures_util::{SinkExt, StreamExt};
    use serde_json::{json, Value};
    use tokio_tungstenite::tungstenite::{
        handshake::server::{Request, Response},
        Message,
    };
    // The server handshake callback signature is defined by tungstenite.
    #[allow(clippy::result_large_err)]
    #[tokio::test]
    async fn observes_obs28_replay_saved() -> Result<()> {
        let tcp = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = tcp.local_addr()?.port();
        let (ready, mut receive) = tokio::sync::mpsc::channel(2);
        let task = tokio::spawn(async move {
            for _ in 0..2 {
                let (sock, _) = tcp.accept().await?;
                let mut ws = tokio_tungstenite::accept_hdr_async(
                    sock,
                    |req: &Request, mut response: Response| {
                        if req.headers().contains_key("sec-websocket-protocol") {
                            response.headers_mut().insert(
                                "sec-websocket-protocol",
                                "obswebsocket.json".parse().unwrap(),
                            );
                        }
                        Ok(response)
                    },
                )
                .await?;
                let frame = |value: Value| Message::text(value.to_string());
                ws.send(frame(
                    json!({"op":0,"d":{"obsWebSocketVersion":"5.0.1","rpcVersion":1}}),
                ))
                .await?;
                ws.next().await.context("No identify")??;
                ws.send(frame(json!({"op":2,"d":{"negotiatedRpcVersion":1}})))
                    .await?;
                let req: Value = serde_json::from_str(
                    ws.next().await.context("No version request")??.to_text()?,
                )?;
                ws.send(frame(json!({"op":7,"d":{"requestType":"GetVersion","requestId":req["d"]["requestId"],"requestStatus":{"result":true,"code":100},"responseData":{"obsVersion":"28.0.0","obsWebSocketVersion":"5.0.1","rpcVersion":1,"availableRequests":[],"supportedImageFormats":[],"platform":"windows","platformDescription":"test"}}}))).await?;
                receive.recv().await.context("Client stopped")?;
                ws.send(frame(json!({"op":5,"d":{"eventType":"ReplayBufferSaved","eventIntent":64,"eventData":{"savedReplayPath":"synthetic-replay.mp4"}}}))).await?;
            }
            Ok::<_, anyhow::Error>(())
        });
        let mut next = Some(super::connect("127.0.0.1", port, "").await?);
        for _ in 0..2 {
            let client = match next.take() {
                Some(c) => c,
                None => {
                    tokio::time::timeout(
                        std::time::Duration::from_secs(4),
                        super::reconnect(
                            "127.0.0.1",
                            port,
                            "",
                            std::time::Duration::from_millis(10),
                        ),
                    )
                    .await?
                }
            };
            let mut events = client.events()?;
            ready.send(()).await.unwrap();
            let event = tokio::time::timeout(std::time::Duration::from_secs(3), events.next())
                .await?
                .context("No replay event")?;
            assert!(
                matches!(event,obws::events::Event::ReplayBufferSaved{path} if path==std::path::Path::new("synthetic-replay.mp4"))
            );
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                while events.next().await.is_some() {}
            })
            .await?;
        }
        task.await??;
        Ok(())
    }
}
