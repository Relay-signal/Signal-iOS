//! Wire-compatible with protocol/protobuf/relay.v1.proto. Kept small so no
//! system protoc installation is needed. Compatibility is tested below.
pub const VERSION: u32 = 1;

#[derive(Clone, PartialEq, prost::Message)]
pub struct CreateConversation {
    #[prost(string, tag = "1")]
    pub peer_device: String,
    #[prost(string, tag = "2")]
    pub key_package_hash: String,
    #[prost(string, tag = "3")]
    pub group_id: String,
    #[prost(bytes = "vec", tag = "4")]
    pub welcome: Vec<u8>,
    #[prost(string, tag = "5")]
    pub message_id: String,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct SendMessage {
    #[prost(string, tag = "1")]
    pub group_id: String,
    #[prost(string, tag = "2")]
    pub message_id: String,
    #[prost(bytes = "vec", tag = "3")]
    pub ciphertext: Vec<u8>,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct Delivery {
    #[prost(uint64, tag = "1")]
    pub sequence: u64,
    #[prost(string, tag = "2")]
    pub group_id: String,
    #[prost(string, tag = "3")]
    pub message_id: String,
    #[prost(string, tag = "4")]
    pub sender_device: String,
    #[prost(string, tag = "5")]
    pub sender_username: String,
    #[prost(uint32, tag = "6")]
    pub kind: u32,
    #[prost(bytes = "vec", tag = "7")]
    pub payload: Vec<u8>,
    #[prost(uint64, tag = "8")]
    pub created_at: u64,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct DeliveryBatch {
    #[prost(message, repeated, tag = "1")]
    pub events: Vec<Delivery>,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct ServerHello {
    #[prost(uint32, tag = "1")]
    pub protocol_version: u32,
    #[prost(string, tag = "2")]
    pub instance_id: String,
    #[prost(bool, tag = "3")]
    pub messaging_available: bool,
}
#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;
    #[test]
    fn stable_v1_wire_fixture() {
        let hello = ServerHello {
            protocol_version: 1,
            instance_id: "a".into(),
            messaging_available: false,
        };
        assert_eq!(hello.encode_to_vec(), [8, 1, 18, 1, 97]);
        assert_eq!(ServerHello::decode(&[8, 1, 18, 1, 97][..]).unwrap(), hello);
    }
    #[test]
    fn truncated_input_is_rejected() {
        assert!(ServerHello::decode(&[18, 255][..]).is_err());
    }
    #[test]
    fn encrypted_send_wire_fixture() {
        let message = SendMessage {
            group_id: "a".into(),
            message_id: "b".into(),
            ciphertext: vec![0, 255],
        };
        let fixture = [10, 1, 97, 18, 1, 98, 26, 2, 0, 255];
        assert_eq!(message.encode_to_vec(), fixture);
        assert_eq!(SendMessage::decode(&fixture[..]).unwrap(), message);
    }
}

pub mod images;
