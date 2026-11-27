extern crate romiddle_escrow as esc;
use {
    anchor_lang::{
        prelude::Pubkey,
        solana_program::{instruction::{AccountMeta, Instruction}, system_program},
        AccountDeserialize, AnchorSerialize, InstructionData, ToAccountMetas,
    },
    esc::{state::{Observation, Order, Terms}, *},
    litesvm::LiteSVM,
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

fn pda(seeds: &[&[u8]], program: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(seeds, program).0
}

fn send(svm: &mut LiteSVM, ixs: &[Instruction], payer: &Keypair) -> Result<(), String> {
    let bh = svm.latest_blockhash();
    let msg = Message::new_with_blockhash(ixs, Some(&payer.pubkey()), &bh);
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[payer]).unwrap();
    let r = svm.send_transaction(tx).map(|_| ()).map_err(|e| format!("{:?}", e.meta.logs));
    svm.expire_blockhash();
    r
}

fn set_time(svm: &mut LiteSVM, t: i64) {
    let mut c: Clock = svm.get_sysvar();
    c.unix_timestamp = t;
    svm.set_sysvar(&c);
}

struct Env {
    svm: LiteSVM,
    authority: Keypair,
    signer: Keypair,
    oracle: Keypair,
    state: Pubkey,
    config: Pubkey,
}

fn init_state_ix(oracle: &Pubkey) -> Instruction {
    Instruction::new_with_bytes(
        local_forwarder::ID,
        &local_forwarder::instruction::InitState {}.data(),
        local_forwarder::accounts::InitState {
            oracle: *oracle,
            state: pda(&[local_forwarder::STATE_SEED, oracle.as_ref()], &local_forwarder::ID),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    )
}

fn setup() -> Env {
    let mut svm = LiteSVM::new();
    svm.add_program(esc::ID, include_bytes!(concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/romiddle_escrow.so"))).unwrap();
    svm.add_program(local_forwarder::ID, include_bytes!(concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/local_forwarder.so"))).unwrap();
    set_time(&mut svm, T0);
    let authority = Keypair::new();
    let signer = Keypair::new();
    let oracle = Keypair::new();
    for k in [&authority, &signer, &oracle] {
        svm.airdrop(&k.pubkey(), 10 * SOL).unwrap();
    }
    let programdata = pda(&[esc::ID.as_ref()], &LOADER);
    let mut acc = svm.get_account(&programdata).unwrap();
    acc.data[12] = 1;
    acc.data[13..45].copy_from_slice(authority.pubkey().as_ref());
    svm.set_account(programdata, acc).unwrap();

    send(&mut svm, &[init_state_ix(&oracle.pubkey())], &oracle).unwrap();
    let state = pda(&[local_forwarder::STATE_SEED, oracle.pubkey().as_ref()], &local_forwarder::ID);
    let init = Instruction::new_with_bytes(
        esc::ID,
        &esc::instruction::Initialize {
            order_signer: signer.pubkey(),
            fee_recipient: Pubkey::new_unique(),
            forwarder_program: local_forwarder::ID,
            forwarder_state: state,
            workflow_owner: WF_OWNER,
            network_id: NETWORK,
        }
        .data(),
        esc::accounts::Initialize {
            authority: authority.pubkey(),
            config: pda(&[CONFIG_SEED], &esc::ID),
            index: pda(&[INDEX_SEED], &esc::ID),
            program: esc::ID,
            program_data: programdata,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    send(&mut svm, &[init], &authority).unwrap();
    Env { svm, authority, signer, oracle, state, config: pda(&[CONFIG_SEED], &esc::ID) }
}

fn funded(env: &mut Env) -> [u8; 32] {
    let t = Terms {
        reference: [7; 32], price: SOL, fee: SOL / 20, refund_fee: SOL / 100,
        seller: Pubkey::new_unique(), buyer: Pubkey::new_unique(),
        seller_roblox_id: 156, buyer_roblox_id: 261, item_asset_id: 1_193_534, item_uaid: 314_736,
        filler_asset_id: 1_082_932, filler_uaid: 115_160, warranty: 86_400, pay_by: T0 + 3600,
    };
    let id = order_id_of(&t).unwrap();
    env.svm.airdrop(&pda(&[DEPOSIT_SEED, &id], &esc::ID), t.price).unwrap();
    let ix = Instruction::new_with_bytes(
        esc::ID,
        &esc::instruction::Fund { order_id: id, terms: t.clone() }.data(),
        esc::accounts::Fund {
            signer: env.signer.pubkey(), config: env.config, index: pda(&[INDEX_SEED], &esc::ID),
            order: pda(&[ORDER_SEED, &id], &esc::ID), deposit: pda(&[DEPOSIT_SEED, &id], &esc::ID),
            buyer: t.buyer, system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    let signer = env.signer.insecure_clone();
    send(&mut env.svm, &[ix], &signer).unwrap();
    id
}

fn metadata() -> Vec<u8> {
    let mut m = vec![0u8; 32];
    m.extend_from_slice(b"localrelay");
    m.extend_from_slice(&WF_OWNER);
    m.extend_from_slice(&[0, 0]);
    m
}

fn delivered_report(id: [u8; 32], at: i64) -> Vec<u8> {
    let mut out = Vec::new();
    Observation { network_id: NETWORK, observed_at: at, order_id: id, seller: ITEM_NONE, buyer: ITEM_HAS, filler: FILLER_ABSENT }
        .serialize(&mut out)
        .unwrap();
    out
}

fn relay_ix(oracle: Pubkey, state: Pubkey, config: Pubkey, id: [u8; 32], report: Vec<u8>) -> Instruction {
    let authority = pda(&[local_forwarder::FORWARDER_SEED, state.as_ref(), esc::ID.as_ref()], &local_forwarder::ID);
    let mut accounts = local_forwarder::accounts::Report { state, oracle, forwarder_authority: authority, receiver_program: esc::ID }.to_account_metas(None);
    accounts.push(AccountMeta::new_readonly(config, false));
    accounts.push(AccountMeta::new(pda(&[ORDER_SEED, &id], &esc::ID), false));
    Instruction::new_with_bytes(local_forwarder::ID, &local_forwarder::instruction::Report { metadata: metadata(), report }.data(), accounts)
}

fn order(env: &Env, id: &[u8; 32]) -> Order {
    let a = env.svm.get_account(&pda(&[ORDER_SEED, id], &esc::ID)).unwrap();
    Order::try_deserialize(&mut a.data.as_slice()).unwrap()
}

#[test]
fn the_oracle_report_reaches_the_escrow() {
    let mut env = setup();
    let id = funded(&mut env);
    set_time(&mut env.svm, T0 + 600);
    let ix = relay_ix(env.oracle.pubkey(), env.state, env.config, id, delivered_report(id, T0 + 600));
    let oracle = env.oracle.insecure_clone();
    send(&mut env.svm, &[ix], &oracle).unwrap();
    let o = order(&env, &id);
    assert_eq!(o.state, STATE_DELIVERED);
    assert_eq!(o.delivered_at, T0 + 600);
}

#[test]
fn another_key_cannot_report_through_the_trusted_state() {
    let mut env = setup();
    let id = funded(&mut env);
    let attacker = Keypair::new();
    env.svm.airdrop(&attacker.pubkey(), SOL).unwrap();
    set_time(&mut env.svm, T0 + 600);
    let ix = relay_ix(attacker.pubkey(), env.state, env.config, id, delivered_report(id, T0 + 600));
    assert!(send(&mut env.svm, &[ix], &attacker).is_err());
    assert_eq!(order(&env, &id).state, STATE_ACTIVE);
}

#[test]
fn a_state_of_its_own_gets_an_attacker_nowhere() {
    let mut env = setup();
    let id = funded(&mut env);
    let attacker = Keypair::new();
    env.svm.airdrop(&attacker.pubkey(), SOL).unwrap();
    send(&mut env.svm, &[init_state_ix(&attacker.pubkey())], &attacker).unwrap();
    let their_state = pda(&[local_forwarder::STATE_SEED, attacker.pubkey().as_ref()], &local_forwarder::ID);
    set_time(&mut env.svm, T0 + 600);
    let ix = relay_ix(attacker.pubkey(), their_state, env.config, id, delivered_report(id, T0 + 600));
    let err = send(&mut env.svm, &[ix], &attacker).unwrap_err();
    assert!(err.contains("InvalidForwarderState"), "{err}");
    assert_eq!(order(&env, &id).state, STATE_ACTIVE);
}

fn admin_ix(owner: Pubkey, data: Vec<u8>) -> Instruction {
    Instruction::new_with_bytes(esc::ID, &data, esc::accounts::Admin { owner, config: pda(&[CONFIG_SEED], &esc::ID) }.to_account_metas(None))
}

fn apply_forwarder_ix(program: Pubkey, state: Pubkey) -> Instruction {
    Instruction::new_with_bytes(
        esc::ID,
        &esc::instruction::ApplyForwarder { program, state }.data(),
        esc::accounts::ApplyChange { config: pda(&[CONFIG_SEED], &esc::ID) }.to_account_metas(None),
    )
}

#[test]
fn the_forwarder_switches_program_and_state_at_once_after_two_days() {
    let mut env = setup();
    let id = funded(&mut env);
    let new_program = Pubkey::new_unique();
    let new_state = Pubkey::new_unique();
    let owner = env.authority.insecure_clone();
    send(&mut env.svm, &[admin_ix(owner.pubkey(), esc::instruction::ProposeForwarder { program: new_program, state: new_state }.data())], &owner).unwrap();
    set_time(&mut env.svm, T0 + 600);
    let oracle = env.oracle.insecure_clone();
    send(&mut env.svm, &[relay_ix(oracle.pubkey(), env.state, env.config, id, delivered_report(id, T0 + 600))], &oracle).unwrap();
    set_time(&mut env.svm, T0 + 2 * 86_400 - 1);
    assert!(send(&mut env.svm, &[apply_forwarder_ix(new_program, new_state)], &oracle).unwrap_err().contains("TooEarly"));
    set_time(&mut env.svm, T0 + 2 * 86_400);
    assert!(send(&mut env.svm, &[apply_forwarder_ix(new_program, Pubkey::new_unique())], &oracle).is_err());
    send(&mut env.svm, &[apply_forwarder_ix(new_program, new_state)], &oracle).unwrap();
    let a = env.svm.get_account(&env.config).unwrap();
    let c = esc::state::Config::try_deserialize(&mut a.data.as_slice()).unwrap();
    assert_eq!((c.forwarder_program, c.forwarder_state, c.pending_kind), (new_program, new_state, 0));
    set_time(&mut env.svm, T0 + 2 * 86_400 + 60);
    let mut r = Vec::new();
    Observation { network_id: NETWORK, observed_at: T0 + 2 * 86_400 + 60, order_id: id, seller: ITEM_NONE, buyer: ITEM_HAS, filler: FILLER_ABSENT }.serialize(&mut r).unwrap();
    assert!(send(&mut env.svm, &[relay_ix(oracle.pubkey(), env.state, env.config, id, r)], &oracle).is_err());
}

#[test]
fn only_the_owner_proposes_a_forwarder() {
    let mut env = setup();
    let stranger = Keypair::new();
    env.svm.airdrop(&stranger.pubkey(), SOL).unwrap();
    let ix = admin_ix(stranger.pubkey(), esc::instruction::ProposeForwarder { program: Pubkey::new_unique(), state: Pubkey::new_unique() }.data());
    assert!(send(&mut env.svm, &[ix], &stranger).unwrap_err().contains("NotOwner"));
}

#[test]
fn a_state_cannot_be_created_twice_or_for_someone_else() {
    let mut env = setup();
    let oracle = env.oracle.insecure_clone();
    assert!(send(&mut env.svm, &[init_state_ix(&oracle.pubkey())], &oracle).is_err());
    let other = Keypair::new();
    let payer = env.signer.insecure_clone();
    let mut ix = init_state_ix(&other.pubkey());
    ix.accounts[0].is_signer = false;
    assert!(send(&mut env.svm, &[ix], &payer).is_err());
}
