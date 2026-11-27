extern crate romiddle_escrow as esc;
use {
    anchor_lang::{
        prelude::Pubkey,
        solana_program::{instruction::{AccountMeta, Instruction}, system_program},
        AccountDeserialize, AnchorSerialize, InstructionData, ToAccountMetas,
    },
    litesvm::LiteSVM,
    esc::{state::{Config, Index, Observation, Order, Terms}, *},
    solana_account::Account,
    solana_clock::Clock,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

const SOL: u64 = 1_000_000_000;
const NETWORK: u8 = 2;
const WF_OWNER: [u8; 20] = [0xA0; 20];
const T0: i64 = 1_800_000_000;
const LOADER: Pubkey = anchor_lang::solana_program::bpf_loader_upgradeable::ID;

struct Env {
    svm: LiteSVM,
    authority: Keypair,
    signer: Keypair,
    fee: Pubkey,
    fwd_state: Pubkey,
    config: Pubkey,
    index: Pubkey,
}

fn pda(seeds: &[&[u8]], program: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(seeds, program).0
}

fn send(svm: &mut LiteSVM, ixs: &[Instruction], payer: &Keypair, signers: &[&Keypair]) -> Result<(), String> {
    let bh = svm.latest_blockhash();
    let msg = Message::new_with_blockhash(ixs, Some(&payer.pubkey()), &bh);
    let mut all: Vec<&Keypair> = vec![payer];
    all.extend_from_slice(signers);
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &all).unwrap();
    let r = svm.send_transaction(tx).map(|_| ()).map_err(|e| format!("{:?}", e.meta.logs));
    svm.expire_blockhash();
    r
}

fn set_time(svm: &mut LiteSVM, t: i64) {
    let mut c: Clock = svm.get_sysvar();
    c.unix_timestamp = t;
    svm.set_sysvar(&c);
}

fn read<T: AccountDeserialize>(svm: &LiteSVM, key: &Pubkey) -> T {
    let a = svm.get_account(key).unwrap();
    T::try_deserialize(&mut a.data.as_slice()).unwrap()
}

fn balance(svm: &LiteSVM, key: &Pubkey) -> u64 {
    svm.get_account(key).map(|a| a.lamports).unwrap_or(0)
}

fn set_upgrade_authority(svm: &mut LiteSVM, authority: &Pubkey) {
    let programdata = pda(&[esc::ID.as_ref()], &LOADER);
    let mut acc = svm.get_account(&programdata).unwrap();
    acc.data[12] = 1;
    acc.data[13..45].copy_from_slice(authority.as_ref());
    svm.set_account(programdata, acc).unwrap();
}

fn initialize_ix(env_auth: &Pubkey, signer: &Pubkey, fee: &Pubkey, fwd_state: &Pubkey) -> Instruction {
    Instruction::new_with_bytes(
        esc::ID,
        &esc::instruction::Initialize {
            order_signer: *signer,
            fee_recipient: *fee,
            forwarder_program: test_forwarder::ID,
            forwarder_state: *fwd_state,
            workflow_owner: WF_OWNER,
            network_id: NETWORK,
        }
        .data(),
        esc::accounts::Initialize {
            authority: *env_auth,
            config: pda(&[CONFIG_SEED], &esc::ID),
            index: pda(&[INDEX_SEED], &esc::ID),
            program: esc::ID,
            program_data: pda(&[esc::ID.as_ref()], &LOADER),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    )
}

fn setup() -> Env {
    let mut svm = LiteSVM::new();
    svm.add_program(esc::ID, include_bytes!(concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/romiddle_escrow.so"))).unwrap();
    svm.add_program(test_forwarder::ID, include_bytes!(concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/test_forwarder.so"))).unwrap();
    set_time(&mut svm, T0);
    let authority = Keypair::new();
    let signer = Keypair::new();
    let fee = Pubkey::new_unique();
    svm.airdrop(&authority.pubkey(), 10 * SOL).unwrap();
    svm.airdrop(&signer.pubkey(), 10 * SOL).unwrap();
    svm.airdrop(&fee, SOL).unwrap();
    let fwd_state = Pubkey::new_unique();
    svm.set_account(fwd_state, Account { lamports: SOL, data: vec![0; 8], owner: test_forwarder::ID, executable: false, rent_epoch: 0 }).unwrap();
    set_upgrade_authority(&mut svm, &authority.pubkey());
    let ix = initialize_ix(&authority.pubkey(), &signer.pubkey(), &fee, &fwd_state);
    send(&mut svm, &[ix], &authority, &[]).unwrap();
    Env { svm, authority, signer, fee, fwd_state, config: pda(&[CONFIG_SEED], &esc::ID), index: pda(&[INDEX_SEED], &esc::ID) }
}

fn terms(seller: Pubkey, buyer: Pubkey, warranty: u32, n: u8) -> Terms {
    Terms {
        reference: [n; 32],
        price: SOL,
        fee: SOL / 20,
        refund_fee: SOL / 100,
        seller,
        buyer,
        seller_roblox_id: 156,
        buyer_roblox_id: 261,
        item_asset_id: 1_193_534,
        item_uaid: 314_736,
        filler_asset_id: 1_082_932,
        filler_uaid: 115_160,
        warranty,
        pay_by: T0 + 3600,
    }
}

fn fund_ix(env: &Env, signer: &Pubkey, t: &Terms) -> (Instruction, [u8; 32]) {
    let id = order_id_of(t).unwrap();
    let ix = Instruction::new_with_bytes(
        esc::ID,
        &esc::instruction::Fund { order_id: id, terms: t.clone() }.data(),
        esc::accounts::Fund {
            signer: *signer,
            config: env.config,
            index: env.index,
            order: pda(&[ORDER_SEED, &id], &esc::ID),
            deposit: pda(&[DEPOSIT_SEED, &id], &esc::ID),
            buyer: t.buyer,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    (ix, id)
}

fn pay_deposit(env: &mut Env, id: &[u8; 32], lamports: u64) {
    let deposit = pda(&[DEPOSIT_SEED, id], &esc::ID);
    env.svm.airdrop(&deposit, lamports).unwrap();
}

fn funded(env: &mut Env, seller: Pubkey, buyer: Pubkey, warranty: u32, n: u8) -> [u8; 32] {
    let t = terms(seller, buyer, warranty, n);
    let (ix, id) = fund_ix(env, &env.signer.pubkey(), &t);
    pay_deposit(env, &id, t.price);
    let signer = env.signer.insecure_clone();
    send(&mut env.svm, &[ix], &signer, &[]).unwrap();
    id
}

fn metadata(owner: [u8; 20]) -> Vec<u8> {
    let mut m = vec![0x11; 32];
    m.extend_from_slice(&[0x22; 10]);
    m.extend_from_slice(&owner);
    m.extend_from_slice(&[0, 1]);
    m
}

fn report_bytes(id: [u8; 32], at: i64, seller: u8, buyer: u8, filler: u8, network: u8) -> Vec<u8> {
    let mut out = Vec::new();
    Observation { network_id: network, observed_at: at, order_id: id, seller, buyer, filler }.serialize(&mut out).unwrap();
    out
}

fn forward(env: &mut Env, fwd_program: Pubkey, state: Pubkey, id: [u8; 32], meta: Vec<u8>, report: Vec<u8>) -> Result<(), String> {
    let authority = pda(&[FORWARDER_SEED, state.as_ref(), esc::ID.as_ref()], &fwd_program);
    let mut accounts = test_forwarder::accounts::Forward { state, forwarder_authority: authority, receiver_program: esc::ID }.to_account_metas(None);
    accounts.push(AccountMeta::new_readonly(env.config, false));
    accounts.push(AccountMeta::new(pda(&[ORDER_SEED, &id], &esc::ID), false));
    let ix = Instruction::new_with_bytes(fwd_program, &test_forwarder::instruction::Forward { metadata: meta, report }.data(), accounts);
    let payer = env.signer.insecure_clone();
    send(&mut env.svm, &[ix], &payer, &[])
}

fn observe_now(env: &mut Env, id: [u8; 32], at: i64, seller: u8, buyer: u8, filler: u8) {
    set_time(&mut env.svm, at);
    let (state, meta, rep) = (env.fwd_state, metadata(WF_OWNER), report_bytes(id, at, seller, buyer, filler, NETWORK));
    forward(env, test_forwarder::ID, state, id, meta, rep).unwrap();
}

fn settle_ix(env: &Env, id: [u8; 32], seller: Pubkey, buyer: Pubkey, rent_payer: Pubkey) -> Instruction {
    Instruction::new_with_bytes(
        esc::ID,
        &esc::instruction::Settle {}.data(),
        esc::accounts::Settle {
            order: pda(&[ORDER_SEED, &id], &esc::ID),
            config: env.config,
            index: env.index,
            seller,
            buyer,
            fee_recipient: env.fee,
            rent_payer,
        }
        .to_account_metas(None),
    )
}

#[test]
fn only_the_upgrade_authority_can_initialize() {
    let mut svm = LiteSVM::new();
    svm.add_program(esc::ID, include_bytes!(concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/romiddle_escrow.so"))).unwrap();
    let real = Keypair::new();
    let attacker = Keypair::new();
    svm.airdrop(&attacker.pubkey(), SOL).unwrap();
    set_upgrade_authority(&mut svm, &real.pubkey());
    let ix = initialize_ix(&attacker.pubkey(), &attacker.pubkey(), &attacker.pubkey(), &Pubkey::new_unique());
    let err = send(&mut svm, &[ix], &attacker, &[]).unwrap_err();
    assert!(err.contains("NotUpgradeAuthority"), "{err}");
}

#[test]
fn funds_a_paid_order_and_returns_overpayment() {
    let mut env = setup();
    let (seller, buyer) = (Pubkey::new_unique(), Pubkey::new_unique());
    let t = terms(seller, buyer, 86_400, 1);
    let (ix, id) = fund_ix(&env, &env.signer.pubkey(), &t);
    pay_deposit(&mut env, &id, t.price + 250_000_000);
    let signer = env.signer.insecure_clone();
    send(&mut env.svm, &[ix], &signer, &[]).unwrap();
    let order: Order = read(&env.svm, &pda(&[ORDER_SEED, &id], &esc::ID));
    assert_eq!(order.state, STATE_ACTIVE);
    assert_eq!(order.item_uaid, 314_736);
    assert_eq!(balance(&env.svm, &buyer), 250_000_000);
    assert_eq!(balance(&env.svm, &pda(&[DEPOSIT_SEED, &id], &esc::ID)), 0);
    let index: Index = read(&env.svm, &env.index);
    assert_eq!(index.open, vec![id]);
}

#[test]
fn only_our_signer_can_fund() {
    let mut env = setup();
    let attacker = Keypair::new();
    env.svm.airdrop(&attacker.pubkey(), SOL).unwrap();
    let t = terms(Pubkey::new_unique(), Pubkey::new_unique(), 0, 1);
    let (ix, id) = fund_ix(&env, &attacker.pubkey(), &t);
    pay_deposit(&mut env, &id, t.price);
    let err = send(&mut env.svm, &[ix], &attacker, &[]).unwrap_err();
    assert!(err.contains("NotOrderSigner"), "{err}");
}

#[test]
fn refuses_underpaid_late_and_mismatched_orders() {
    let mut env = setup();
    let signer = env.signer.insecure_clone();
    let t = terms(Pubkey::new_unique(), Pubkey::new_unique(), 0, 1);
    let (ix, id) = fund_ix(&env, &signer.pubkey(), &t);
    pay_deposit(&mut env, &id, t.price - 1);
    assert!(send(&mut env.svm, &[ix.clone()], &signer, &[]).unwrap_err().contains("Underpaid"));
    let mut changed = t.clone();
    changed.seller = Pubkey::new_unique();
    let mut bad = fund_ix(&env, &signer.pubkey(), &changed).0;
    bad.data = esc::instruction::Fund { order_id: id, terms: changed }.data();
    assert!(send(&mut env.svm, &[bad], &signer, &[]).is_err());
    set_time(&mut env.svm, T0 + 3601);
    pay_deposit(&mut env, &id, 1);
    assert!(send(&mut env.svm, &[ix], &signer, &[]).unwrap_err().contains("PayByPassed"));
}

#[test]
fn a_report_from_our_workflow_releases_a_no_warranty_order() {
    let mut env = setup();
    let id = funded(&mut env, Pubkey::new_unique(), Pubkey::new_unique(), 0, 1);
    observe_now(&mut env, id, T0 + 120, ITEM_NONE, ITEM_HAS, FILLER_ABSENT);
    let order: Order = read(&env.svm, &pda(&[ORDER_SEED, &id], &esc::ID));
    assert_eq!(order.state, STATE_RELEASED);
}

#[test]
fn refuses_another_workflow_owner() {
    let mut env = setup();
    let id = funded(&mut env, Pubkey::new_unique(), Pubkey::new_unique(), 0, 1);
    set_time(&mut env.svm, T0 + 120);
    let state = env.fwd_state;
    let err = forward(&mut env, test_forwarder::ID, state, id, metadata([0xEE; 20]), report_bytes(id, T0 + 120, ITEM_NONE, ITEM_HAS, FILLER_ABSENT, NETWORK)).unwrap_err();
    assert!(err.contains("WrongWorkflow"), "{err}");
}

#[test]
fn refuses_a_direct_call_without_the_forwarder() {
    let mut env = setup();
    let id = funded(&mut env, Pubkey::new_unique(), Pubkey::new_unique(), 0, 1);
    let fake_authority = Keypair::new();
    let ix = Instruction::new_with_bytes(
        esc::ID,
        &esc::instruction::OnReport { metadata: metadata(WF_OWNER), report: report_bytes(id, T0, ITEM_NONE, ITEM_HAS, FILLER_ABSENT, NETWORK) }.data(),
        esc::accounts::OnReport { state: env.fwd_state, forwarder_authority: fake_authority.pubkey(), config: env.config, order: pda(&[ORDER_SEED, &id], &esc::ID) }
            .to_account_metas(None),
    );
    let payer = env.signer.insecure_clone();
    let err = send(&mut env.svm, &[ix], &payer, &[&fake_authority]).unwrap_err();
    assert!(err.contains("InvalidForwarderAuthority"), "{err}");
}

#[test]
fn refuses_a_state_account_the_forwarder_does_not_own() {
    let mut env = setup();
    let id = funded(&mut env, Pubkey::new_unique(), Pubkey::new_unique(), 0, 1);
    let other = Pubkey::new_unique();
    env.svm.set_account(other, Account { lamports: SOL, data: vec![0; 8], owner: test_forwarder::ID, executable: false, rent_epoch: 0 }).unwrap();
    let err = forward(&mut env, test_forwarder::ID, other, id, metadata(WF_OWNER), report_bytes(id, T0, ITEM_NONE, ITEM_HAS, FILLER_ABSENT, NETWORK)).unwrap_err();
    assert!(err.contains("InvalidForwarderState"), "{err}");
}

#[test]
fn refuses_another_network_and_the_future() {
    let mut env = setup();
    let id = funded(&mut env, Pubkey::new_unique(), Pubkey::new_unique(), 0, 1);
    let state = env.fwd_state;
    let err = forward(&mut env, test_forwarder::ID, state, id, metadata(WF_OWNER), report_bytes(id, T0, ITEM_NONE, ITEM_HAS, FILLER_ABSENT, 1)).unwrap_err();
    assert!(err.contains("WrongNetwork"), "{err}");
    let err = forward(&mut env, test_forwarder::ID, state, id, metadata(WF_OWNER), report_bytes(id, T0 + 3600, ITEM_NONE, ITEM_HAS, FILLER_ABSENT, NETWORK)).unwrap_err();
    assert!(err.contains("FutureObservation"), "{err}");
}

#[test]
fn a_report_cannot_be_aimed_at_another_order() {
    let mut env = setup();
    let a = funded(&mut env, Pubkey::new_unique(), Pubkey::new_unique(), 0, 1);
    let b = funded(&mut env, Pubkey::new_unique(), Pubkey::new_unique(), 0, 2);
    let state = env.fwd_state;
    let err = forward(&mut env, test_forwarder::ID, state, b, metadata(WF_OWNER), report_bytes(a, T0, ITEM_NONE, ITEM_HAS, FILLER_ABSENT, NETWORK)).unwrap_err();
    assert!(err.contains("WrongOrder"), "{err}");
}

#[test]
fn settle_pays_exactly_the_stored_accounts_and_anyone_may_call_it() {
    let mut env = setup();
    let (seller, buyer) = (Pubkey::new_unique(), Pubkey::new_unique());
    let id = funded(&mut env, seller, buyer, 0, 1);
    observe_now(&mut env, id, T0 + 120, ITEM_NONE, ITEM_HAS, FILLER_ABSENT);

    let stranger = Keypair::new();
    env.svm.airdrop(&stranger.pubkey(), SOL).unwrap();
    let rent_payer = env.signer.pubkey();
    let thief = Pubkey::new_unique();
    let bad = settle_ix(&env, id, thief, buyer, rent_payer);
    assert!(send(&mut env.svm, &[bad], &stranger, &[]).unwrap_err().contains("WrongAccount"));

    let fee_before = balance(&env.svm, &env.fee);
    let payer_before = balance(&env.svm, &rent_payer);
    let ix = settle_ix(&env, id, seller, buyer, rent_payer);
    send(&mut env.svm, &[ix.clone()], &stranger, &[]).unwrap();
    assert_eq!(balance(&env.svm, &seller), SOL - SOL / 20);
    assert_eq!(balance(&env.svm, &env.fee) - fee_before, SOL / 20);
    assert!(balance(&env.svm, &rent_payer) > payer_before);
    assert_eq!(balance(&env.svm, &pda(&[ORDER_SEED, &id], &esc::ID)), 0);
    assert!(read::<Index>(&env.svm, &env.index).open.is_empty());
    assert!(send(&mut env.svm, &[ix], &stranger, &[]).is_err());
}

#[test]
fn not_delivered_refunds_the_buyer() {
    let mut env = setup();
    let (seller, buyer) = (Pubkey::new_unique(), Pubkey::new_unique());
    let id = funded(&mut env, seller, buyer, 0, 1);
    observe_now(&mut env, id, T0 + 20 * 60, ITEM_HAS, ITEM_NONE, FILLER_UNKNOWN);
    observe_now(&mut env, id, T0 + 50 * 60, ITEM_HAS, ITEM_NONE, FILLER_UNKNOWN);
    let ix = settle_ix(&env, id, seller, buyer, env.signer.pubkey());
    let payer = env.signer.insecure_clone();
    send(&mut env.svm, &[ix], &payer, &[]).unwrap();
    assert_eq!(balance(&env.svm, &buyer), SOL - SOL / 100);
    assert_eq!(balance(&env.svm, &seller), 0);
}

#[test]
fn an_undecided_order_cannot_be_settled() {
    let mut env = setup();
    let (seller, buyer) = (Pubkey::new_unique(), Pubkey::new_unique());
    let id = funded(&mut env, seller, buyer, 7 * 86_400, 1);
    let ix = settle_ix(&env, id, seller, buyer, env.signer.pubkey());
    let payer = env.signer.insecure_clone();
    assert!(send(&mut env.svm, &[ix], &payer, &[]).unwrap_err().contains("WrongState"));
}

#[test]
fn warranty_release_and_stuck_refund_wait_for_their_deadlines() {
    let mut env = setup();
    let id = funded(&mut env, Pubkey::new_unique(), Pubkey::new_unique(), 86_400, 1);
    let id2 = funded(&mut env, Pubkey::new_unique(), Pubkey::new_unique(), 0, 2);
    observe_now(&mut env, id, T0 + 60, ITEM_NONE, ITEM_HAS, FILLER_ABSENT);
    let order = pda(&[ORDER_SEED, &id], &esc::ID);
    let release = Instruction::new_with_bytes(esc::ID, &esc::instruction::Release {}.data(), esc::accounts::Deadline { order }.to_account_metas(None));
    let payer = env.signer.insecure_clone();
    set_time(&mut env.svm, T0 + 60 + 86_400 + 3 * 3600 - 1);
    assert!(send(&mut env.svm, &[release.clone()], &payer, &[]).unwrap_err().contains("TooEarly"));
    set_time(&mut env.svm, T0 + 60 + 86_400 + 3 * 3600);
    send(&mut env.svm, &[release], &payer, &[]).unwrap();
    assert_eq!(read::<Order>(&env.svm, &order).state, STATE_RELEASED);

    let order2 = pda(&[ORDER_SEED, &id2], &esc::ID);
    let stuck = Instruction::new_with_bytes(esc::ID, &esc::instruction::RefundStuck {}.data(), esc::accounts::Deadline { order: order2 }.to_account_metas(None));
    set_time(&mut env.svm, T0 + 14 * 86_400 - 1);
    assert!(send(&mut env.svm, &[stuck.clone()], &payer, &[]).unwrap_err().contains("TooEarly"));
    let funded_at = read::<Order>(&env.svm, &order2).funded_at;
    set_time(&mut env.svm, funded_at + 14 * 86_400);
    send(&mut env.svm, &[stuck], &payer, &[]).unwrap();
    assert_eq!(read::<Order>(&env.svm, &order2).state, STATE_REFUNDED);
}

#[test]
fn refund_unfunded_returns_a_late_payment_only_after_pay_by() {
    let mut env = setup();
    let buyer = Pubkey::new_unique();
    let t = terms(Pubkey::new_unique(), buyer, 0, 1);
    let id = order_id_of(&t).unwrap();
    pay_deposit(&mut env, &id, SOL / 2);
    let ix = Instruction::new_with_bytes(
        esc::ID,
        &esc::instruction::RefundUnfunded { order_id: id, terms: t.clone() }.data(),
        esc::accounts::RefundUnfunded {
            config: env.config,
            order: pda(&[ORDER_SEED, &id], &esc::ID),
            deposit: pda(&[DEPOSIT_SEED, &id], &esc::ID),
            buyer,
            fee_recipient: env.fee,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    let payer = env.signer.insecure_clone();
    assert!(send(&mut env.svm, &[ix.clone()], &payer, &[]).unwrap_err().contains("NotExpiredYet"));
    set_time(&mut env.svm, t.pay_by + 1);
    send(&mut env.svm, &[ix], &payer, &[]).unwrap();
    assert_eq!(balance(&env.svm, &buyer), SOL / 2 - SOL / 100);
}

#[test]
fn a_stranger_funding_the_order_address_cannot_block_refund_unfunded() {
    let mut env = setup();
    let buyer = Pubkey::new_unique();
    let t = terms(Pubkey::new_unique(), buyer, 0, 7);
    let id = order_id_of(&t).unwrap();
    pay_deposit(&mut env, &id, SOL / 2);
    let order = pda(&[ORDER_SEED, &id], &esc::ID);
    env.svm.airdrop(&order, SOL / 1000).unwrap();
    let ix = Instruction::new_with_bytes(
        esc::ID,
        &esc::instruction::RefundUnfunded { order_id: id, terms: t.clone() }.data(),
        esc::accounts::RefundUnfunded {
            config: env.config,
            order,
            deposit: pda(&[DEPOSIT_SEED, &id], &esc::ID),
            buyer,
            fee_recipient: env.fee,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    let payer = env.signer.insecure_clone();
    set_time(&mut env.svm, t.pay_by + 1);
    send(&mut env.svm, &[ix], &payer, &[]).unwrap();
    assert_eq!(balance(&env.svm, &buyer), SOL / 2 - SOL / 100);
}

#[test]
fn changes_wait_two_days_and_only_the_owner_proposes() {
    let mut env = setup();
    let new_signer = Pubkey::new_unique();
    let propose = |owner: Pubkey| Instruction::new_with_bytes(
        esc::ID,
        &esc::instruction::ProposeChange { kind: KIND_SIGNER, value: new_signer.to_bytes() }.data(),
        esc::accounts::Admin { owner, config: pda(&[CONFIG_SEED], &esc::ID) }.to_account_metas(None),
    );
    let attacker = Keypair::new();
    env.svm.airdrop(&attacker.pubkey(), SOL).unwrap();
    assert!(send(&mut env.svm, &[propose(attacker.pubkey())], &attacker, &[]).unwrap_err().contains("NotOwner"));
    let authority = env.authority.insecure_clone();
    send(&mut env.svm, &[propose(authority.pubkey())], &authority, &[]).unwrap();
    let apply = Instruction::new_with_bytes(esc::ID, &esc::instruction::ApplyChange {}.data(), esc::accounts::ApplyChange { config: env.config }.to_account_metas(None));
    set_time(&mut env.svm, T0 + 2 * 86_400 - 1);
    assert!(send(&mut env.svm, &[apply.clone()], &attacker, &[]).unwrap_err().contains("TooEarly"));
    set_time(&mut env.svm, T0 + 2 * 86_400);
    send(&mut env.svm, &[apply], &attacker, &[]).unwrap();
    assert_eq!(read::<Config>(&env.svm, &env.config).order_signer, new_signer);
}

#[test]
fn pause_blocks_new_orders_but_not_held_money() {
    let mut env = setup();
    let (seller, buyer) = (Pubkey::new_unique(), Pubkey::new_unique());
    let id = funded(&mut env, seller, buyer, 0, 1);
    let authority = env.authority.insecure_clone();
    let pause = Instruction::new_with_bytes(
        esc::ID,
        &esc::instruction::SetPaused { paused: true }.data(),
        esc::accounts::Admin { owner: authority.pubkey(), config: env.config }.to_account_metas(None),
    );
    send(&mut env.svm, &[pause], &authority, &[]).unwrap();
    let t = terms(Pubkey::new_unique(), Pubkey::new_unique(), 0, 9);
    let (ix, id2) = fund_ix(&env, &env.signer.pubkey(), &t);
    pay_deposit(&mut env, &id2, t.price);
    let signer = env.signer.insecure_clone();
    assert!(send(&mut env.svm, &[ix], &signer, &[]).unwrap_err().contains("Paused"));
    observe_now(&mut env, id, T0 + 120, ITEM_NONE, ITEM_HAS, FILLER_ABSENT);
    let ix = settle_ix(&env, id, seller, buyer, env.signer.pubkey());
    send(&mut env.svm, &[ix], &signer, &[]).unwrap();
    assert_eq!(balance(&env.svm, &seller), SOL - SOL / 20);
}

fn vector_terms() -> Terms {
    Terms {
        reference: [7u8; 32],
        price: 5_000_000_000,
        fee: 250_000_000,
        refund_fee: 5_000,
        seller: Pubkey::new_from_array([1u8; 32]),
        buyer: Pubkey::new_from_array([2u8; 32]),
        seller_roblox_id: 111,
        buyer_roblox_id: 222,
        item_asset_id: 333,
        item_uaid: 444,
        filler_asset_id: 555,
        filler_uaid: 666,
        warranty: 86_400,
        pay_by: 1_800_000_000,
    }
}

#[test]
fn order_id_vector() {
    let id = esc::order_id_of(&vector_terms()).unwrap();
    let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
    println!("VECTOR {hex}");
    assert_eq!(hex, "dd001610b7262dbe51d50acc693cb99e0a66913c0c03878d24a0375b2696f857");
}
