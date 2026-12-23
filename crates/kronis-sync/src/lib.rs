pub mod error;
pub mod identity;
pub mod oauth;
pub mod protocol;
pub mod space;

pub use error::{Result, SyncError};
pub use identity::{
    default_data_dir, generate_signing_key, load_or_generate_signing_key, parse_signature_hex,
    parse_verifying_key_hex, pubkey_fingerprint, pubkey_hex, urlencoding_encode,
    user_hash_from_sub, write_private_file,
};
pub use oauth::{
    account_from_id_token, account_from_sub, build_pkce_auth_url, decode_id_token_claims,
    exchange_code_for_account, issue_session_token, load_or_create_offline_account,
    oauth_credentials_from_env, owner_handle_for_user_hash, random_salt_hex,
    salted_secret_hash_hex, sanitize_avatar_url, space_id_for_user_hash,
    verify_salted_secret_hash, verify_session_token, verify_session_token_at, AccountRegistry,
    GoogleClaims, LocalAccount, OAuthConfig, PkceAuthRequest,
};
pub use protocol::{
    handle_sync_connection, pull_from_peer, read_frame, serve_sync, sync_bidirectional,
    sync_bidirectional_delta_shared, sync_bidirectional_shared, write_frame, SpaceRegistration,
    SyncMsg, SyncPullResult, SyncServerState, MAX_SYNC_FRAME_BYTES,
};
pub use space::{
    authorize_peer_for_space, CapabilityRole, Device, Person, Space, SpaceCapability, SpaceKind,
};
