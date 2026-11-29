// SPDX-License-Identifier: UNLICENSED
pragma solidity 0.8.38;

import {IERC20} from "@openzeppelin/contracts/token/ERC20/IERC20.sol";
import {SafeERC20} from "@openzeppelin/contracts/token/ERC20/utils/SafeERC20.sol";
import {Clones} from "@openzeppelin/contracts/proxy/Clones.sol";
import {EIP712} from "@openzeppelin/contracts/utils/cryptography/EIP712.sol";
import {ECDSA} from "@openzeppelin/contracts/utils/cryptography/ECDSA.sol";
import {MessageHashUtils} from "@openzeppelin/contracts/utils/cryptography/MessageHashUtils.sol";
import {Ownable, Ownable2Step} from "@openzeppelin/contracts/access/Ownable2Step.sol";
import {ReentrancyGuard} from "@openzeppelin/contracts/utils/ReentrancyGuard.sol";
import {IERC165} from "@openzeppelin/contracts/utils/introspection/IERC165.sol";

interface IReceiver is IERC165 {
    function onReport(bytes calldata metadata, bytes calldata report) external;
}

contract EscrowDepositBox {
    using SafeERC20 for IERC20;

    error NotEscrow();
    error NativeTransferFailed();

    address payable public immutable ESCROW;

    constructor() {
        ESCROW = payable(msg.sender);
    }

    receive() external payable {}

    function pull(address token) external returns (uint256 amount) {
        if (msg.sender != ESCROW) revert NotEscrow();
        if (token == address(0)) {
            amount = address(this).balance;
            if (amount != 0) {
                (bool ok,) = ESCROW.call{value: amount}("");
                if (!ok) revert NativeTransferFailed();
            }
        } else {
            amount = IERC20(token).balanceOf(address(this));
            if (amount != 0) IERC20(token).safeTransfer(ESCROW, amount);
        }
    }
}

contract RoMiddleEscrow is IReceiver, EIP712, Ownable2Step, ReentrancyGuard {
    using SafeERC20 for IERC20;

    struct Terms {
        bytes32 ref;
        address token;
        uint256 price;
        uint256 fee;
        uint256 refundFee;
        address seller;
        address buyer;
        uint64 sellerRobloxId;
        uint64 buyerRobloxId;
        uint64 itemAssetId;
        uint64 itemUaid;
        uint64 fillerAssetId;
        uint64 fillerUaid;
        uint32 warranty;
        uint64 payBy;
    }

    bytes32 public constant TERMS_TYPEHASH = keccak256(
        "Terms(bytes32 ref,address token,uint256 price,uint256 fee,uint256 refundFee,address seller,address buyer,uint64 sellerRobloxId,uint64 buyerRobloxId,uint64 itemAssetId,uint64 itemUaid,uint64 fillerAssetId,uint64 fillerUaid,uint32 warranty,uint64 payBy)"
    );

    bytes32 private constant DOMAIN_TYPEHASH =
        keccak256("EIP712Domain(string name,string version,uint256 chainId,address verifyingContract)");

    enum State {
        None,
        Active,
        Delivered,
        Released,
        Refunded,
        Expired
    }

    struct Order {

        State state;
        bool fillerSeen;
        bool flagged;
        uint32 warranty;
        uint64 fundedAt;
        uint64 deliveredAt;
        uint64 lastObservedAt;

        uint64 privateSince;
        uint64 notDeliveredSince;
        uint64 goneSince;
        uint64 lastNoFillerAt;

        address token;
        uint64 sellerRobloxId;
        address seller;
        uint64 buyerRobloxId;
        address buyer;
        uint64 itemAssetId;

        uint128 price;
        uint128 fee;
        uint128 refundFee;
        uint64 itemUaid;
        uint64 fillerAssetId;
        uint64 fillerUaid;
    }

    struct Observation {
        bytes32 orderId;
        uint8 seller;
        uint8 buyer;
        uint8 filler;
    }

    uint8 public constant ITEM_UNKNOWN = 0;
    uint8 public constant ITEM_HAS = 1;
    uint8 public constant ITEM_NONE = 2;

    uint8 public constant ITEM_HIDDEN = 3;

    uint8 public constant FILLER_UNKNOWN = 0;
    uint8 public constant FILLER_ABSENT = 1;
    uint8 public constant FILLER_BACK_HELD = 2;
    uint8 public constant FILLER_BACK_UNHELD = 3;

    uint8 public constant REASON_NOT_DELIVERED = 1;
    uint8 public constant REASON_ITEM_MOVED = 2;
    uint8 public constant REASON_REVERSED = 3;
    uint8 public constant REASON_STUCK = 4;
    uint8 public constant REASON_RETURNED = 5;

    uint64 public constant TRADE_WINDOW = 20 minutes;
    uint64 public constant NOT_DELIVERED_CONFIRM = 30 minutes;
    uint64 public constant PRIVATE_GRACE = 30 minutes;
    uint64 public constant SELLER_UNREADABLE_AFTER = 1 days;
    uint64 public constant STUCK_AFTER = 14 days;
    uint64 public constant FILLER_GAP_MAX = 44 hours;
    uint64 public constant REPORT_GRACE = 3 hours;
    uint64 public constant MAX_FUTURE_SKEW = 10 minutes;
    uint64 public constant TIMELOCK = 2 days;
    uint256 public constant PAY_GAS = 50_000;

    uint256 public constant MIN_GAS_PER_OBSERVATION = 250_000;

    enum Param {
        Signer,
        FeeRecipient,
        Forwarder,
        WorkflowOwner,
        WorkflowId
    }

    struct Pending {
        bytes32 value;
        uint64 eta;
    }

    address public immutable BOX_IMPLEMENTATION;

    address public orderSigner;
    address public feeRecipient;
    address public forwarder;
    address public workflowOwner;
    bytes32 public workflowId;
    bool public paused;

    mapping(bytes32 => Order) private _orders;
    mapping(Param => Pending) public pending;

    mapping(address => mapping(address => uint256)) public claimable;
    mapping(address => uint256) public totalClaimable;

    mapping(address => uint256) public totalEscrowed;

    bytes32[] private _open;
    mapping(bytes32 => uint256) private _openIndex;

    bool private transient _pulling;

    event OrderFunded(bytes32 indexed orderId, bytes32 indexed ref, address token, uint256 price, uint256 received);
    event Delivered(bytes32 indexed orderId, uint64 at);
    event Released(bytes32 indexed orderId, uint256 toSeller, uint256 fee, bool warrantyVoid);
    event Refunded(bytes32 indexed orderId, uint8 reason, uint256 toBuyer, uint256 fee);
    event SellerFlagged(bytes32 indexed orderId, uint64 sellerRobloxId, uint8 reason);
    event Expired(bytes32 indexed orderId, uint256 refunded);
    event StraySent(bytes32 indexed orderId, address token, uint256 amount);
    event ForeignSwept(bytes32 indexed orderId, uint256 indexed sourceChainId, address token, uint256 amount);
    event PayoutQueued(address indexed to, address indexed token, uint256 amount);
    event Claimed(address indexed to, address indexed token, uint256 amount);
    event Paused(bool paused);
    event ParamProposed(Param indexed param, bytes32 value, uint64 eta);
    event ParamApplied(Param indexed param, bytes32 value);
    event ParamCancelled(Param indexed param);

    error ZeroAddress();
    error IsPaused();
    error OrderExists();
    error PayByPassed();
    error NotExpiredYet();
    error BadTerms();
    error BadSignature();
    error Underpaid(uint256 received, uint256 price);
    error NotForwarder();
    error BadMetadata();
    error WrongWorkflow();
    error WrongTarget();
    error FutureObservation();
    error WrongState();
    error TooEarly();
    error NothingToClaim();
    error ClaimFailed();
    error NoPending();
    error UnexpectedNative();

    constructor(address owner_, address signer_, address feeRecipient_, address forwarder_, address workflowOwner_)
        EIP712("RoMiddleEscrow", "1")
        Ownable(owner_)
    {
        if (signer_ == address(0) || feeRecipient_ == address(0) || forwarder_ == address(0) || workflowOwner_ == address(0)) {
            revert ZeroAddress();
        }
        orderSigner = signer_;
        feeRecipient = feeRecipient_;
        forwarder = forwarder_;
        workflowOwner = workflowOwner_;
        BOX_IMPLEMENTATION = address(new EscrowDepositBox());
    }

    receive() external payable {
        if (!_pulling) revert UnexpectedNative();
    }

    function orderIdOf(Terms calldata t) public view returns (bytes32) {
        return _hashTypedDataV4(keccak256(abi.encode(TERMS_TYPEHASH, t)));
    }

    function depositAddress(bytes32 orderId) public view returns (address) {
        return Clones.predictDeterministicAddress(BOX_IMPLEMENTATION, orderId, address(this));
    }

    function getOrder(bytes32 orderId) external view returns (Order memory) {
        return _orders[orderId];
    }

    function openCount() external view returns (uint256) {
        return _open.length;
    }

    function openOrders(uint256 offset, uint256 limit) external view returns (bytes32[] memory ids, Order[] memory list) {
        uint256 n = _open.length;
        uint256 end = offset + limit > n ? n : offset + limit;
        uint256 len = end > offset ? end - offset : 0;
        ids = new bytes32[](len);
        list = new Order[](len);
        for (uint256 i = 0; i < len; ++i) {
            ids[i] = _open[offset + i];
            list[i] = _orders[ids[i]];
        }
    }

    function supportsInterface(bytes4 interfaceId) external pure returns (bool) {
        return interfaceId == type(IReceiver).interfaceId || interfaceId == type(IERC165).interfaceId;
    }

    function fund(Terms calldata t, bytes calldata signature) external nonReentrant returns (bytes32 orderId) {
        if (paused) revert IsPaused();
        orderId = orderIdOf(t);
        if (_orders[orderId].state != State.None) revert OrderExists();
        if (block.timestamp > t.payBy) revert PayByPassed();
        _checkTerms(t);
        if (ECDSA.recover(orderId, signature) != orderSigner) revert BadSignature();

        uint256 received = _pullFromBox(orderId, t.token);
        if (received < t.price) revert Underpaid(received, t.price);

        Order storage o = _orders[orderId];
        o.state = State.Active;
        o.warranty = t.warranty;
        o.fundedAt = uint64(block.timestamp);
        o.token = t.token;
        o.seller = t.seller;
        o.buyer = t.buyer;

        o.price = uint128(t.price);
        o.fee = uint128(t.fee);
        o.refundFee = uint128(t.refundFee);
        o.sellerRobloxId = t.sellerRobloxId;
        o.buyerRobloxId = t.buyerRobloxId;
        o.itemAssetId = t.itemAssetId;
        o.itemUaid = t.itemUaid;
        o.fillerAssetId = t.fillerAssetId;
        o.fillerUaid = t.fillerUaid;
        totalEscrowed[t.token] += t.price;
        _open.push(orderId);
        _openIndex[orderId] = _open.length;
        emit OrderFunded(orderId, t.ref, t.token, t.price, received);

        if (received > t.price) _pay(t.token, t.buyer, received - t.price);
    }

    function refundUnfunded(Terms calldata t) external nonReentrant returns (bytes32 orderId) {
        orderId = orderIdOf(t);
        Order storage o = _orders[orderId];
        if (o.state != State.None) revert OrderExists();
        if (block.timestamp <= t.payBy) revert NotExpiredYet();
        if (t.buyer == address(0)) revert BadTerms();

        uint256 amount = _pullFromBox(orderId, t.token);
        o.state = State.Expired;
        o.token = t.token;
        o.buyer = t.buyer;
        o.seller = t.seller;
        uint256 keep = amount < t.refundFee ? amount : t.refundFee;
        if (keep != 0) _pay(t.token, feeRecipient, keep);
        if (amount - keep != 0) _pay(t.token, t.buyer, amount - keep);
        emit Expired(orderId, amount - keep);
    }

    function sweepStray(bytes32 orderId, address token) external nonReentrant {
        Order storage o = _orders[orderId];
        if (o.state == State.None) revert WrongState();
        uint256 amount = _pullFromBox(orderId, token);
        if (amount != 0) _pay(token, o.buyer, amount);
        emit StraySent(orderId, token, amount);
    }

    function sweepForeign(uint256 sourceChainId, Terms calldata t, address token) external nonReentrant returns (bytes32 orderId) {
        if (sourceChainId == block.chainid) revert WrongTarget();
        if (t.buyer == address(0)) revert BadTerms();
        orderId = foreignOrderIdOf(sourceChainId, t);
        if (_orders[orderId].state != State.None) revert OrderExists();
        uint256 amount = _pullFromBox(orderId, token);
        if (amount != 0) _pay(token, t.buyer, amount);
        emit ForeignSwept(orderId, sourceChainId, token, amount);
    }

    function foreignOrderIdOf(uint256 chainId, Terms calldata t) public view returns (bytes32) {
        bytes32 domain = keccak256(
            abi.encode(DOMAIN_TYPEHASH, keccak256(bytes("RoMiddleEscrow")), keccak256(bytes("1")), chainId, address(this))
        );
        return MessageHashUtils.toTypedDataHash(domain, keccak256(abi.encode(TERMS_TYPEHASH, t)));
    }

    function onReport(bytes calldata metadata, bytes calldata report) external nonReentrant {
        if (msg.sender != forwarder) revert NotForwarder();

        if (metadata.length < 62) revert BadMetadata();
        bytes32 id = bytes32(metadata[0:32]);
        address author = address(bytes20(metadata[42:62]));
        if (author != workflowOwner) revert WrongWorkflow();
        if (workflowId != bytes32(0) && id != workflowId) revert WrongWorkflow();

        (uint256 chainId, address target, uint64 observedAt, Observation[] memory obs) =
            abi.decode(report, (uint256, address, uint64, Observation[]));
        if (chainId != block.chainid || target != address(this)) revert WrongTarget();
        if (observedAt > block.timestamp + MAX_FUTURE_SKEW) revert FutureObservation();

        for (uint256 i = 0; i < obs.length; ++i) {

            if (gasleft() < MIN_GAS_PER_OBSERVATION) break;
            _observe(obs[i], observedAt);
        }
    }

    function _observe(Observation memory ob, uint64 at) private {

        if (ob.seller > ITEM_HIDDEN || ob.buyer > ITEM_HIDDEN || ob.filler > FILLER_BACK_UNHELD) return;
        Order storage o = _orders[ob.orderId];
        if (o.state != State.Active && o.state != State.Delivered) return;
        if (at <= o.lastObservedAt || at < o.fundedAt) return;
        o.lastObservedAt = at;
        if (o.state == State.Active) _observeActive(ob, o, at);
        else _observeWarranty(ob, o, at);
    }

    function _observeActive(Observation memory ob, Order storage o, uint64 at) private {
        bytes32 id = ob.orderId;
        if (ob.buyer == ITEM_HAS) {
            _deliver(id, o, at, ob.filler);
            return;
        }

        if (ob.seller == ITEM_NONE && ob.buyer == ITEM_HIDDEN) {
            o.notDeliveredSince = 0;
            o.goneSince = 0;
            if (o.privateSince == 0) {
                o.privateSince = at;
            } else if (at - o.privateSince >= PRIVATE_GRACE) {
                _release(id, o, true);
            }
            return;
        }
        o.privateSince = 0;
        if (at < o.fundedAt + TRADE_WINDOW) return;

        if (ob.seller == ITEM_HAS) {
            o.goneSince = 0;

            if (o.notDeliveredSince == 0) {
                o.notDeliveredSince = at;
            } else if (at - o.notDeliveredSince >= NOT_DELIVERED_CONFIRM) {
                _refund(id, o, REASON_NOT_DELIVERED, false);
            }
            return;
        }
        o.notDeliveredSince = 0;

        bool sellerUnreadable = ob.seller == ITEM_UNKNOWN || ob.seller == ITEM_HIDDEN;
        bool gone = ob.buyer == ITEM_NONE
            && (ob.seller == ITEM_NONE || (sellerUnreadable && at >= o.fundedAt + SELLER_UNREADABLE_AFTER));
        if (!gone) {
            o.goneSince = 0;
            return;
        }
        if (o.goneSince == 0) {
            o.goneSince = at;
        } else if (at - o.goneSince >= NOT_DELIVERED_CONFIRM) {
            _refund(id, o, REASON_ITEM_MOVED, true);
        }
    }

    function _observeWarranty(Observation memory ob, Order storage o, uint64 at) private {
        if (at > o.deliveredAt + o.warranty) return;

        if (ob.seller == ITEM_HAS && ob.buyer != ITEM_HAS) {
            if (o.notDeliveredSince == 0) {
                o.notDeliveredSince = at;
            } else if (at - o.notDeliveredSince >= NOT_DELIVERED_CONFIRM) {
                _refund(ob.orderId, o, REASON_RETURNED, true);
            }
            return;
        }
        if (ob.seller == ITEM_NONE) o.notDeliveredSince = 0;
        if (ob.buyer == ITEM_UNKNOWN || ob.buyer == ITEM_HIDDEN) return;
        if (ob.filler == FILLER_ABSENT) {
            o.lastNoFillerAt = at;
            return;
        }
        if (o.fillerSeen) return;
        if (ob.filler == FILLER_BACK_HELD) {
            o.fillerSeen = true;
            return;
        }
        if (ob.filler == FILLER_BACK_UNHELD) {

            if (ob.buyer == ITEM_NONE && o.lastNoFillerAt != 0 && at - o.lastNoFillerAt < FILLER_GAP_MAX) {
                _refund(ob.orderId, o, REASON_REVERSED, true);
            } else {
                o.fillerSeen = true;
            }
        }
    }

    function _deliver(bytes32 id, Order storage o, uint64 at, uint8 filler) private {
        o.deliveredAt = at;

        o.notDeliveredSince = 0;
        o.goneSince = 0;
        o.privateSince = 0;
        emit Delivered(id, at);
        if (o.warranty == 0) {
            _release(id, o, false);
            return;
        }
        o.state = State.Delivered;
        if (filler == FILLER_ABSENT) o.lastNoFillerAt = at;
    }

    function release(bytes32 orderId) external nonReentrant {
        Order storage o = _orders[orderId];
        if (o.state != State.Delivered) revert WrongState();
        if (block.timestamp < uint256(o.deliveredAt) + o.warranty + REPORT_GRACE) revert TooEarly();
        _release(orderId, o, false);
    }

    function refundStuck(bytes32 orderId) external nonReentrant {
        Order storage o = _orders[orderId];
        if (o.state != State.Active) revert WrongState();
        if (block.timestamp < uint256(o.fundedAt) + STUCK_AFTER) revert TooEarly();
        _refund(orderId, o, REASON_STUCK, false);
    }

    function claim(address to, address token) external nonReentrant {
        uint256 amount = claimable[to][token];
        if (amount == 0) revert NothingToClaim();
        claimable[to][token] = 0;
        totalClaimable[token] -= amount;
        if (!_send(token, to, amount, gasleft())) revert ClaimFailed();
        emit Claimed(to, token, amount);
    }

    function _release(bytes32 id, Order storage o, bool warrantyVoid) private {
        o.state = State.Released;
        _close(id, o);
        uint256 toSeller = o.price - o.fee;
        if (toSeller != 0) _pay(o.token, o.seller, toSeller);
        if (o.fee != 0) _pay(o.token, feeRecipient, o.fee);
        emit Released(id, toSeller, o.fee, warrantyVoid);
    }

    function _refund(bytes32 id, Order storage o, uint8 reason, bool flag) private {
        o.state = State.Refunded;
        _close(id, o);
        uint256 toBuyer = o.price - o.refundFee;
        if (toBuyer != 0) _pay(o.token, o.buyer, toBuyer);
        if (o.refundFee != 0) _pay(o.token, feeRecipient, o.refundFee);
        emit Refunded(id, reason, toBuyer, o.refundFee);
        if (flag) {
            o.flagged = true;
            emit SellerFlagged(id, o.sellerRobloxId, reason);
        }
    }

    function _close(bytes32 id, Order storage o) private {
        totalEscrowed[o.token] -= o.price;
        uint256 idx = _openIndex[id];
        uint256 last = _open.length;
        if (idx != last) {
            bytes32 moved = _open[last - 1];
            _open[idx - 1] = moved;
            _openIndex[moved] = idx;
        }
        _open.pop();
        delete _openIndex[id];
    }

    function _pay(address token, address to, uint256 amount) private {
        if (_send(token, to, amount, PAY_GAS)) return;
        claimable[to][token] += amount;
        totalClaimable[token] += amount;
        emit PayoutQueued(to, token, amount);
    }

    function _send(address token, address to, uint256 amount, uint256 gasLimit) private returns (bool ok) {
        if (token == address(0)) {

            assembly ("memory-safe") {
                ok := call(gasLimit, to, amount, 0, 0, 0, 0)
            }
        } else {
            ok = IERC20(token).trySafeTransfer(to, amount);
        }
    }

    function _pullFromBox(bytes32 orderId, address token) private returns (uint256 received) {
        address box = depositAddress(orderId);
        if (box.code.length == 0) Clones.cloneDeterministic(BOX_IMPLEMENTATION, orderId);
        uint256 before = token == address(0) ? address(this).balance : IERC20(token).balanceOf(address(this));
        _pulling = true;
        EscrowDepositBox(payable(box)).pull(token);
        _pulling = false;
        uint256 afterBal = token == address(0) ? address(this).balance : IERC20(token).balanceOf(address(this));
        received = afterBal - before;
    }

    function _checkTerms(Terms calldata t) private pure {
        if (t.seller == address(0) || t.buyer == address(0) || t.price == 0) revert BadTerms();
        if (t.price > type(uint128).max || t.fee > t.price || t.refundFee > t.price) revert BadTerms();
        if (t.warranty != 0 && t.warranty != 1 days && t.warranty != 3 days && t.warranty != 7 days) revert BadTerms();
        if (t.itemUaid == 0 || t.fillerUaid == 0 || t.sellerRobloxId == 0 || t.buyerRobloxId == 0) revert BadTerms();
        if (t.itemAssetId == 0 || t.fillerAssetId == 0) revert BadTerms();

        if (t.itemUaid == t.fillerUaid || t.sellerRobloxId == t.buyerRobloxId) revert BadTerms();
    }

    function setPaused(bool value) external onlyOwner {
        paused = value;
        emit Paused(value);
    }

    function propose(Param param, bytes32 value) external onlyOwner {
        if (param != Param.WorkflowId && value == bytes32(0)) revert ZeroAddress();

        if (param != Param.WorkflowId && uint256(value) >> 160 != 0) revert BadTerms();
        uint64 eta = uint64(block.timestamp) + TIMELOCK;
        pending[param] = Pending(value, eta);
        emit ParamProposed(param, value, eta);
    }

    function cancel(Param param) external onlyOwner {
        delete pending[param];
        emit ParamCancelled(param);
    }

    function applyParam(Param param) external {
        Pending memory p = pending[param];
        if (p.eta == 0) revert NoPending();
        if (block.timestamp < p.eta) revert TooEarly();
        delete pending[param];
        address a = address(uint160(uint256(p.value)));
        if (param == Param.Signer) orderSigner = a;
        else if (param == Param.FeeRecipient) feeRecipient = a;
        else if (param == Param.Forwarder) forwarder = a;
        else if (param == Param.WorkflowOwner) workflowOwner = a;
        else workflowId = p.value;
        emit ParamApplied(param, p.value);
    }
}
