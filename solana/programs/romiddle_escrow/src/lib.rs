pub mod error;
pub mod rules;
pub mod state;

use anchor_lang::prelude::*;
use anchor_lang::system_program;

pub use error::EscrowError;
pub use rules::*;
pub use state::*;

declare_id!("DkV2kEcTwyJE2CPt1XwfsqZRYLyCKm3HMdzfWGo9ktcz");

pub const CONFIG_SEED: &[u8] = b"config";
pub const ORDER_SEED: &[u8] = b"order";
pub const DEPOSIT_SEED: &[u8] = b"deposit";
pub const INDEX_SEED: &[u8] = b"index";
pub const FORWARDER_SEED: &[u8] = b"forwarder";
pub const DOMAIN: &[u8] = b"RoMiddleEscrow:solana:v1";
pub const TIMELOCK: i64 = 2 * 24 * 3600;
pub const MIN_PAYOUT: u64 = 1_000_000;

pub fn order_id_of(terms: &Terms) -> Result<[u8; 32]> {
    let mut encoded = Vec::with_capacity(256);
    terms.serialize(&mut encoded)?;
    Ok(solana_keccak_hasher::hashv(&[DOMAIN, crate::ID.as_ref(), &encoded]).to_bytes())
}

fn check_terms(t: &Terms) -> Result<()> {
    require!(t.seller != Pubkey::default() && t.buyer != Pubkey::default(), EscrowError::BadTerms);
    require!(t.price > 0 && t.fee <= t.price && t.refund_fee <= t.price, EscrowError::BadTerms);
    require!(t.price - t.fee >= MIN_PAYOUT && t.price - t.refund_fee >= MIN_PAYOUT, EscrowError::BadTerms);
    require!(valid_warranty(t.warranty), EscrowError::BadTerms);
    require!(
        t.item_uaid != 0 && t.filler_uaid != 0 && t.seller_roblox_id != 0 && t.buyer_roblox_id != 0,
        EscrowError::BadTerms
    );
    require!(t.item_asset_id != 0 && t.filler_asset_id != 0, EscrowError::BadTerms);
    require!(t.item_uaid != t.filler_uaid && t.seller_roblox_id != t.buyer_roblox_id, EscrowError::BadTerms);
    Ok(())
}

fn now() -> Result<i64> {
    Ok(Clock::get()?.unix_timestamp)
}

fn clocks(o: &Order) -> Clocks {
    Clocks {
        state: o.state,
        filler_seen: o.filler_seen,
        warranty: o.warranty,
        funded_at: o.funded_at,
        delivered_at: o.delivered_at,
        last_observed_at: o.last_observed_at,
        private_since: o.private_since,
        not_delivered_since: o.not_delivered_since,
        gone_since: o.gone_since,
        last_no_filler_at: o.last_no_filler_at,
    }
}

fn store(o: &mut Order, c: &Clocks) {
    o.state = c.state;
    o.filler_seen = c.filler_seen;
    o.delivered_at = c.delivered_at;
    o.last_observed_at = c.last_observed_at;
    o.private_since = c.private_since;
    o.not_delivered_since = c.not_delivered_since;
    o.gone_since = c.gone_since;
    o.last_no_filler_at = c.last_no_filler_at;
}

fn move_lamports(from: &AccountInfo, to: &AccountInfo, amount: u64) -> Result<()> {
    if amount == 0 {
        return Ok(());
    }
    let from_balance = from.lamports();
    require!(from_balance >= amount, EscrowError::Overflow);
    **from.try_borrow_mut_lamports()? = from_balance - amount;
    let to_balance = to.lamports();
    **to.try_borrow_mut_lamports()? = to_balance.checked_add(amount).ok_or(EscrowError::Overflow)?;
    Ok(())
}

fn move_from_deposit<'info>(
    deposit: &AccountInfo<'info>,
    to: &AccountInfo<'info>,
    order_id: &[u8; 32],
    bump: u8,
    amount: u64,
) -> Result<()> {
    if amount == 0 {
        return Ok(());
    }
    let seeds: &[&[u8]] = &[DEPOSIT_SEED, order_id, &[bump]];
    system_program::transfer(
        CpiContext::new_with_signer(
            system_program::ID,
            system_program::Transfer { from: deposit.clone(), to: to.clone() },
            &[seeds],
        ),
        amount,
    )
}

#[event]
pub struct OrderFunded {
    pub order_id: [u8; 32],
    pub reference: [u8; 32],
    pub price: u64,
    pub received: u64,
}

#[event]
pub struct OrderDecided {
    pub order_id: [u8; 32],
    pub state: u8,
    pub reason: u8,
    pub flagged: bool,
    pub warranty_void: bool,
}

#[event]
pub struct OrderSettled {
    pub order_id: [u8; 32],
    pub to_party: u64,
    pub fee: u64,
}

#[event]
pub struct ChangeProposed {
    pub kind: u8,
    pub value: [u8; 32],
    pub eta: i64,
}

#[event]
pub struct ForwarderProposed {
    pub program: Pubkey,
    pub state: Pubkey,
    pub eta: i64,
}

pub fn forwarder_pair_hash(program: &Pubkey, state: &Pubkey) -> [u8; 32] {
    solana_keccak_hasher::hashv(&[b"RoMiddleEscrow:forwarder", program.as_ref(), state.as_ref()]).to_bytes()
}

#[program]
pub mod romiddle_escrow {
    use super::*;

    pub fn initialize(
        ctx: Context<Initialize>,
        order_signer: Pubkey,
        fee_recipient: Pubkey,
        forwarder_program: Pubkey,
        forwarder_state: Pubkey,
        workflow_owner: [u8; 20],
        network_id: u8,
    ) -> Result<()> {
        require!(
            ctx.accounts.program_data.upgrade_authority_address == Some(ctx.accounts.authority.key()),
            EscrowError::NotUpgradeAuthority
        );
        require!(
            order_signer != Pubkey::default()
                && fee_recipient != Pubkey::default()
                && forwarder_program != Pubkey::default()
                && forwarder_state != Pubkey::default()
                && workflow_owner != [0u8; 20]
                && network_id != 0,
            EscrowError::BadTerms
        );
        let c = &mut ctx.accounts.config;
        c.owner = ctx.accounts.authority.key();
        c.order_signer = order_signer;
        c.fee_recipient = fee_recipient;
        c.forwarder_program = forwarder_program;
        c.forwarder_state = forwarder_state;
        c.workflow_owner = workflow_owner;
        c.workflow_id = [0u8; 32];
        c.network_id = network_id;
        c.paused = false;
        c.pending_kind = 0;
        c.bump = ctx.bumps.config;
        ctx.accounts.index.open = Vec::new();
        Ok(())
    }

    pub fn fund(ctx: Context<Fund>, order_id: [u8; 32], terms: Terms) -> Result<()> {
        let config = &ctx.accounts.config;
        require!(!config.paused, EscrowError::Paused);
        require_keys_eq!(ctx.accounts.signer.key(), config.order_signer, EscrowError::NotOrderSigner);
        require!(order_id_of(&terms)? == order_id, EscrowError::WrongOrderId);
        require!(now()? <= terms.pay_by, EscrowError::PayByPassed);
        check_terms(&terms)?;
        require_keys_eq!(ctx.accounts.buyer.key(), terms.buyer, EscrowError::WrongAccount);

        let received = ctx.accounts.deposit.lamports();
        require!(received >= terms.price, EscrowError::Underpaid);
        let order_info = ctx.accounts.order.to_account_info();
        move_from_deposit(
            &ctx.accounts.deposit.to_account_info(),
            &order_info,
            &order_id,
            ctx.bumps.deposit,
            received,
        )?;
        move_lamports(&order_info, &ctx.accounts.buyer.to_account_info(), received - terms.price)?;

        let index = &mut ctx.accounts.index;
        require!(index.open.len() < MAX_OPEN, EscrowError::IndexFull);
        index.open.push(order_id);

        let o = &mut ctx.accounts.order;
        o.order_id = order_id;
        o.state = STATE_ACTIVE;
        o.filler_seen = false;
        o.flagged = false;
        o.reason = 0;
        o.warranty = terms.warranty;
        o.funded_at = now()?;
        o.seller = terms.seller;
        o.buyer = terms.buyer;
        o.rent_payer = ctx.accounts.signer.key();
        o.price = terms.price;
        o.fee = terms.fee;
        o.refund_fee = terms.refund_fee;
        o.seller_roblox_id = terms.seller_roblox_id;
        o.buyer_roblox_id = terms.buyer_roblox_id;
        o.item_asset_id = terms.item_asset_id;
        o.item_uaid = terms.item_uaid;
        o.filler_asset_id = terms.filler_asset_id;
        o.filler_uaid = terms.filler_uaid;
        o.bump = ctx.bumps.order;
        emit!(OrderFunded { order_id, reference: terms.reference, price: terms.price, received });
        Ok(())
    }

    pub fn on_report(ctx: Context<OnReport>, metadata: Vec<u8>, report: Vec<u8>) -> Result<()> {
        let config = &ctx.accounts.config;
        require_keys_eq!(ctx.accounts.state.key(), config.forwarder_state, EscrowError::InvalidForwarderState);
        require_keys_eq!(*ctx.accounts.state.owner, config.forwarder_program, EscrowError::InvalidForwarderState);
        let (expected, _) = Pubkey::find_program_address(
            &[FORWARDER_SEED, ctx.accounts.state.key().as_ref(), crate::ID.as_ref()],
            &config.forwarder_program,
        );
        require_keys_eq!(ctx.accounts.forwarder_authority.key(), expected, EscrowError::InvalidForwarderAuthority);

        require!(metadata.len() >= 62, EscrowError::BadMetadata);
        require!(metadata[42..62] == config.workflow_owner, EscrowError::WrongWorkflow);
        if config.workflow_id != [0u8; 32] {
            require!(metadata[0..32] == config.workflow_id, EscrowError::WrongWorkflow);
        }

        let ob = Observation::try_from_slice(&report).map_err(|_| error!(EscrowError::BadMetadata))?;
        require!(ob.network_id == config.network_id, EscrowError::WrongNetwork);
        require!(ob.observed_at <= now()? + MAX_FUTURE_SKEW, EscrowError::FutureObservation);
        let o = &mut ctx.accounts.order;
        require!(ob.order_id == o.order_id, EscrowError::WrongOrder);

        let mut c = clocks(o);
        let outcome = observe(&mut c, ob.observed_at, ob.seller, ob.buyer, ob.filler);
        store(o, &c);
        match outcome {
            Outcome::Release { warranty_void } => {
                emit!(OrderDecided { order_id: o.order_id, state: STATE_RELEASED, reason: 0, flagged: false, warranty_void });
            }
            Outcome::Refund { reason, flag } => {
                o.reason = reason;
                o.flagged = flag;
                emit!(OrderDecided { order_id: o.order_id, state: STATE_REFUNDED, reason, flagged: flag, warranty_void: false });
            }
            Outcome::Delivered => {
                emit!(OrderDecided { order_id: o.order_id, state: STATE_DELIVERED, reason: 0, flagged: false, warranty_void: false });
            }
            Outcome::None => {}
        }
        Ok(())
    }

    pub fn release(ctx: Context<Deadline>) -> Result<()> {
        let o = &mut ctx.accounts.order;
        require!(release_due(&clocks(o), now()?), EscrowError::TooEarly);
        o.state = STATE_RELEASED;
        emit!(OrderDecided { order_id: o.order_id, state: STATE_RELEASED, reason: 0, flagged: false, warranty_void: false });
        Ok(())
    }

    pub fn refund_stuck(ctx: Context<Deadline>) -> Result<()> {
        let o = &mut ctx.accounts.order;
        require!(stuck(&clocks(o), now()?), EscrowError::TooEarly);
        o.state = STATE_REFUNDED;
        o.reason = REASON_STUCK;
        emit!(OrderDecided { order_id: o.order_id, state: STATE_REFUNDED, reason: REASON_STUCK, flagged: false, warranty_void: false });
        Ok(())
    }

    pub fn settle(ctx: Context<Settle>) -> Result<()> {
        let o = &ctx.accounts.order;
        let order_info = o.to_account_info();
        let fee_info = ctx.accounts.fee_recipient.to_account_info();
        let (to_party, fee) = match o.state {
            STATE_RELEASED => {
                move_lamports(&order_info, &ctx.accounts.seller.to_account_info(), o.price - o.fee)?;
                move_lamports(&order_info, &fee_info, o.fee)?;
                (o.price - o.fee, o.fee)
            }
            STATE_REFUNDED => {
                move_lamports(&order_info, &ctx.accounts.buyer.to_account_info(), o.price - o.refund_fee)?;
                move_lamports(&order_info, &fee_info, o.refund_fee)?;
                (o.price - o.refund_fee, o.refund_fee)
            }
            _ => return err!(EscrowError::WrongState),
        };
        let order_id = o.order_id;
        ctx.accounts.index.open.retain(|id| *id != order_id);
        emit!(OrderSettled { order_id, to_party, fee });
        Ok(())
    }

    pub fn refund_unfunded(ctx: Context<RefundUnfunded>, order_id: [u8; 32], terms: Terms) -> Result<()> {
        require!(order_id_of(&terms)? == order_id, EscrowError::WrongOrderId);
        require!(now()? > terms.pay_by, EscrowError::NotExpiredYet);
        require_keys_eq!(ctx.accounts.buyer.key(), terms.buyer, EscrowError::WrongAccount);
        require!(*ctx.accounts.order.owner != crate::ID, EscrowError::WrongState);
        let deposit = ctx.accounts.deposit.to_account_info();
        let amount = deposit.lamports();
        let keep = amount.min(terms.refund_fee);
        let bump = ctx.bumps.deposit;
        move_from_deposit(&deposit, &ctx.accounts.fee_recipient.to_account_info(), &order_id, bump, keep)?;
        move_from_deposit(&deposit, &ctx.accounts.buyer.to_account_info(), &order_id, bump, amount - keep)?;
        Ok(())
    }

    pub fn sweep_stray(ctx: Context<SweepStray>) -> Result<()> {
        let order_id = ctx.accounts.order.order_id;
        let deposit = ctx.accounts.deposit.to_account_info();
        let amount = deposit.lamports();
        move_from_deposit(&deposit, &ctx.accounts.buyer.to_account_info(), &order_id, ctx.bumps.deposit, amount)
    }

    pub fn set_paused(ctx: Context<Admin>, paused: bool) -> Result<()> {
        ctx.accounts.config.paused = paused;
        Ok(())
    }

    pub fn propose_change(ctx: Context<Admin>, kind: u8, value: [u8; 32]) -> Result<()> {
        require!((KIND_SIGNER..=KIND_OWNER).contains(&kind), EscrowError::BadTerms);
        if kind != KIND_WORKFLOW_ID {
            require!(value != [0u8; 32], EscrowError::BadTerms);
        }
        let c = &mut ctx.accounts.config;
        c.pending_kind = kind;
        c.pending_value = value;
        c.pending_eta = now()? + TIMELOCK;
        emit!(ChangeProposed { kind, value, eta: c.pending_eta });
        Ok(())
    }

    pub fn propose_forwarder(ctx: Context<Admin>, program: Pubkey, state: Pubkey) -> Result<()> {
        require!(program != Pubkey::default() && state != Pubkey::default(), EscrowError::BadTerms);
        let c = &mut ctx.accounts.config;
        c.pending_kind = KIND_FORWARDER_PAIR;
        c.pending_value = forwarder_pair_hash(&program, &state);
        c.pending_eta = now()? + TIMELOCK;
        emit!(ForwarderProposed { program, state, eta: c.pending_eta });
        Ok(())
    }

    pub fn apply_forwarder(ctx: Context<ApplyChange>, program: Pubkey, state: Pubkey) -> Result<()> {
        let c = &mut ctx.accounts.config;
        require!(c.pending_kind == KIND_FORWARDER_PAIR, EscrowError::NoPending);
        require!(now()? >= c.pending_eta, EscrowError::TooEarly);
        require!(forwarder_pair_hash(&program, &state) == c.pending_value, EscrowError::BadTerms);
        c.forwarder_program = program;
        c.forwarder_state = state;
        c.pending_kind = 0;
        Ok(())
    }

    pub fn cancel_change(ctx: Context<Admin>) -> Result<()> {
        ctx.accounts.config.pending_kind = 0;
        Ok(())
    }

    pub fn apply_change(ctx: Context<ApplyChange>) -> Result<()> {
        let c = &mut ctx.accounts.config;
        require!(c.pending_kind != 0, EscrowError::NoPending);
        require!(now()? >= c.pending_eta, EscrowError::TooEarly);
        let v = c.pending_value;
        match c.pending_kind {
            KIND_SIGNER => c.order_signer = Pubkey::new_from_array(v),
            KIND_FEE_RECIPIENT => c.fee_recipient = Pubkey::new_from_array(v),
            KIND_FORWARDER_PROGRAM => c.forwarder_program = Pubkey::new_from_array(v),
            KIND_FORWARDER_STATE => c.forwarder_state = Pubkey::new_from_array(v),
            KIND_WORKFLOW_OWNER => {
                let mut owner = [0u8; 20];
                owner.copy_from_slice(&v[12..32]);
                c.workflow_owner = owner;
            }
            KIND_WORKFLOW_ID => c.workflow_id = v,
            KIND_OWNER => c.owner = Pubkey::new_from_array(v),
            _ => return err!(EscrowError::NoPending),
        }
        c.pending_kind = 0;
        Ok(())
    }
}

#[derive(Accounts)]
pub struct Initialize<'info> {
    #[account(mut)]
    pub authority: Signer<'info>,
    #[account(init, payer = authority, space = 8 + Config::INIT_SPACE, seeds = [CONFIG_SEED], bump)]
    pub config: Account<'info, Config>,
    #[account(init, payer = authority, space = 8 + Index::INIT_SPACE, seeds = [INDEX_SEED], bump)]
    pub index: Account<'info, Index>,
    #[account(constraint = program.programdata_address()? == Some(program_data.key()) @ EscrowError::NotUpgradeAuthority)]
    pub program: Program<'info, crate::program::RomiddleEscrow>,
    pub program_data: Account<'info, ProgramData>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(order_id: [u8; 32])]
pub struct Fund<'info> {
    #[account(mut)]
    pub signer: Signer<'info>,
    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(mut, seeds = [INDEX_SEED], bump)]
    pub index: Account<'info, Index>,
    #[account(init, payer = signer, space = 8 + Order::INIT_SPACE, seeds = [ORDER_SEED, order_id.as_ref()], bump)]
    pub order: Account<'info, Order>,
    #[account(mut, seeds = [DEPOSIT_SEED, order_id.as_ref()], bump)]
    pub deposit: SystemAccount<'info>,
    #[account(mut)]
    pub buyer: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct OnReport<'info> {
    pub state: UncheckedAccount<'info>,
    pub forwarder_authority: Signer<'info>,
    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(mut, seeds = [ORDER_SEED, order.order_id.as_ref()], bump = order.bump)]
    pub order: Account<'info, Order>,
}

#[derive(Accounts)]
pub struct Deadline<'info> {
    #[account(mut, seeds = [ORDER_SEED, order.order_id.as_ref()], bump = order.bump)]
    pub order: Account<'info, Order>,
}

#[derive(Accounts)]
pub struct Settle<'info> {
    #[account(mut, close = rent_payer, seeds = [ORDER_SEED, order.order_id.as_ref()], bump = order.bump)]
    pub order: Account<'info, Order>,
    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(mut, seeds = [INDEX_SEED], bump)]
    pub index: Account<'info, Index>,
    #[account(mut, address = order.seller @ EscrowError::WrongAccount)]
    pub seller: UncheckedAccount<'info>,
    #[account(mut, address = order.buyer @ EscrowError::WrongAccount)]
    pub buyer: UncheckedAccount<'info>,
    #[account(mut, address = config.fee_recipient @ EscrowError::WrongAccount)]
    pub fee_recipient: UncheckedAccount<'info>,
    #[account(mut, address = order.rent_payer @ EscrowError::WrongAccount)]
    pub rent_payer: UncheckedAccount<'info>,
}

#[derive(Accounts)]
#[instruction(order_id: [u8; 32])]
pub struct RefundUnfunded<'info> {
    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
    #[account(seeds = [ORDER_SEED, order_id.as_ref()], bump)]
    pub order: UncheckedAccount<'info>,
    #[account(mut, seeds = [DEPOSIT_SEED, order_id.as_ref()], bump)]
    pub deposit: SystemAccount<'info>,
    #[account(mut)]
    pub buyer: UncheckedAccount<'info>,
    #[account(mut, address = config.fee_recipient @ EscrowError::WrongAccount)]
    pub fee_recipient: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct SweepStray<'info> {
    #[account(seeds = [ORDER_SEED, order.order_id.as_ref()], bump = order.bump)]
    pub order: Account<'info, Order>,
    #[account(mut, seeds = [DEPOSIT_SEED, order.order_id.as_ref()], bump)]
    pub deposit: SystemAccount<'info>,
    #[account(mut, address = order.buyer @ EscrowError::WrongAccount)]
    pub buyer: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct Admin<'info> {
    pub owner: Signer<'info>,
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump, has_one = owner @ EscrowError::NotOwner)]
    pub config: Account<'info, Config>,
}

#[derive(Accounts)]
pub struct ApplyChange<'info> {
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, Config>,
}
