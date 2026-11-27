use anchor_lang::prelude::*;

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Debug, PartialEq, Eq)]
pub struct Terms {
    pub reference: [u8; 32],
    pub price: u64,
    pub fee: u64,
    pub refund_fee: u64,
    pub seller: Pubkey,
    pub buyer: Pubkey,
    pub seller_roblox_id: u64,
    pub buyer_roblox_id: u64,
    pub item_asset_id: u64,
    pub item_uaid: u64,
    pub filler_asset_id: u64,
    pub filler_uaid: u64,
    pub warranty: u32,
    pub pay_by: i64,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Debug)]
pub struct Observation {
    pub network_id: u8,
    pub observed_at: i64,
    pub order_id: [u8; 32],
    pub seller: u8,
    pub buyer: u8,
    pub filler: u8,
}

pub const KIND_SIGNER: u8 = 1;
pub const KIND_FEE_RECIPIENT: u8 = 2;
pub const KIND_FORWARDER_PROGRAM: u8 = 3;
pub const KIND_FORWARDER_STATE: u8 = 4;
pub const KIND_WORKFLOW_OWNER: u8 = 5;
pub const KIND_WORKFLOW_ID: u8 = 6;
pub const KIND_OWNER: u8 = 7;
pub const KIND_FORWARDER_PAIR: u8 = 8;

#[account]
#[derive(InitSpace)]
pub struct Config {
    pub owner: Pubkey,
    pub order_signer: Pubkey,
    pub fee_recipient: Pubkey,
    pub forwarder_program: Pubkey,
    pub forwarder_state: Pubkey,
    pub workflow_owner: [u8; 20],
    pub workflow_id: [u8; 32],
    pub network_id: u8,
    pub paused: bool,
    pub pending_kind: u8,
    pub pending_value: [u8; 32],
    pub pending_eta: i64,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct Order {
    pub order_id: [u8; 32],
    pub state: u8,
    pub filler_seen: bool,
    pub flagged: bool,
    pub reason: u8,
    pub warranty: u32,
    pub funded_at: i64,
    pub delivered_at: i64,
    pub last_observed_at: i64,
    pub private_since: i64,
    pub not_delivered_since: i64,
    pub gone_since: i64,
    pub last_no_filler_at: i64,
    pub seller: Pubkey,
    pub buyer: Pubkey,
    pub rent_payer: Pubkey,
    pub price: u64,
    pub fee: u64,
    pub refund_fee: u64,
    pub seller_roblox_id: u64,
    pub buyer_roblox_id: u64,
    pub item_asset_id: u64,
    pub item_uaid: u64,
    pub filler_asset_id: u64,
    pub filler_uaid: u64,
    pub bump: u8,
}

pub const MAX_OPEN: usize = 64;

#[account]
#[derive(InitSpace)]
pub struct Index {
    #[max_len(64)]
    pub open: Vec<[u8; 32]>,
}
