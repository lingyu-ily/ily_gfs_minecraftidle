use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{net::SocketAddr, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

const MAX_STATUS_PACKET: usize = 128 * 1024;
const QUERY_TIMEOUT: Duration = Duration::from_secs(3);

pub async fn online_players(target: SocketAddr) -> Result<u32> {
    timeout(QUERY_TIMEOUT, query_status(target))
        .await
        .context("Minecraft status query timed out")?
}

async fn query_status(target: SocketAddr) -> Result<u32> {
    let mut stream = TcpStream::connect(target).await?;
    stream.write_all(&status_request(target)).await?;

    let mut prefix = [0; 5];
    for index in 0..prefix.len() {
        prefix[index] = stream.read_u8().await?;
        if prefix[index] & 0x80 == 0 {
            let (length, _) = varint(&prefix[..=index])?;
            let length = length as usize;
            ensure!(
                (1..=MAX_STATUS_PACKET).contains(&length),
                "invalid status packet size"
            );
            let mut packet = vec![0; length];
            stream.read_exact(&mut packet).await?;
            return parse_players(&packet);
        }
    }
    anyhow::bail!("invalid status packet length")
}

fn status_request(target: SocketAddr) -> Vec<u8> {
    let address = target.ip().to_string();
    let mut handshake = vec![0]; // Handshake packet ID.
    push_varint(&mut handshake, u32::MAX); // Protocol -1 requests a status without selecting a game version.
    push_varint(&mut handshake, address.len() as u32);
    handshake.extend_from_slice(address.as_bytes());
    handshake.extend_from_slice(&target.port().to_be_bytes());
    handshake.push(1); // Status state.

    let mut request = Vec::new();
    push_varint(&mut request, handshake.len() as u32);
    request.extend_from_slice(&handshake);
    request.extend_from_slice(&[1, 0]); // Length and ID of the status request.
    request
}

fn push_varint(output: &mut Vec<u8>, mut value: u32) {
    while value >= 0x80 {
        output.push((value as u8) | 0x80);
        value >>= 7;
    }
    output.push(value as u8);
}

fn varint(input: &[u8]) -> Result<(u32, usize)> {
    let mut value = 0;
    for (index, &byte) in input.iter().take(5).enumerate() {
        ensure!(index != 4 || byte <= 0x0f, "VarInt overflow");
        value |= u32::from(byte & 0x7f) << (7 * index);
        if byte & 0x80 == 0 {
            return Ok((value, index + 1));
        }
    }
    anyhow::bail!("truncated VarInt")
}

fn parse_players(packet: &[u8]) -> Result<u32> {
    #[derive(Deserialize)]
    struct Status {
        players: Players,
    }

    #[derive(Deserialize)]
    struct Players {
        online: u32,
    }

    let (packet_id, header) = varint(packet)?;
    ensure!(packet_id == 0, "unexpected status packet ID");
    let (length, field_size) = varint(&packet[header..])?;
    let json = &packet[header + field_size..];
    ensure!(json.len() == length as usize, "invalid status JSON size");
    let status: Status = serde_json::from_slice(json)?;
    Ok(status.players.online)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    fn status_packet(json: &[u8]) -> Vec<u8> {
        let mut packet = vec![0];
        push_varint(&mut packet, json.len() as u32);
        packet.extend_from_slice(json);
        packet
    }

    #[test]
    fn only_explicit_nonnegative_integer_player_counts_are_valid() {
        assert_eq!(
            parse_players(&status_packet(br#"{"players":{"online":0}}"#)).unwrap(),
            0
        );
        assert_eq!(
            parse_players(&status_packet(br#"{"players":{"online":7}}"#)).unwrap(),
            7
        );
        for invalid in [
            "{}",
            "{\"players\":{}}",
            "{\"players\":{\"online\":-1}}",
            "{\"players\":{\"online\":\"0\"}}",
            "{\"players\":{\"online\":0.0}}",
        ] {
            assert!(parse_players(&status_packet(invalid.as_bytes())).is_err());
        }
        assert!(parse_players(&[0, 1, b'{', b'}']).is_err());
        assert!(parse_players(&[1, 0]).is_err());
        assert!(varint(&[0xff; 5]).is_err());
    }

    #[tokio::test]
    async fn reads_a_fragmented_java_status_reply() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            assert_eq!(stream.read_u8().await.unwrap(), 19);
            let mut incoming = [0; 19];
            stream.read_exact(&mut incoming).await.unwrap();
            assert_eq!(&incoming[..7], &[0, 255, 255, 255, 255, 15, 9]);
            assert_eq!(&incoming[7..16], b"127.0.0.1");
            assert_eq!(&incoming[16..18], &address.port().to_be_bytes());
            assert_eq!(incoming[18], 1);
            let mut remainder = [0; 2];
            stream.read_exact(&mut remainder).await.unwrap();
            assert_eq!(remainder, [1, 0]);

            let response = status_packet(br#"{"players":{"online":3}}"#);
            stream.write_u8(response.len() as u8).await.unwrap();
            stream.write_all(&response[..3]).await.unwrap();
            tokio::task::yield_now().await;
            stream.write_all(&response[3..]).await.unwrap();
        });
        assert_eq!(online_players(address).await.unwrap(), 3);
        server.await.unwrap();
    }
}
