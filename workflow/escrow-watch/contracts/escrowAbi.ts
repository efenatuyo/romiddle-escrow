export const escrowAbi = [
    {
        "type": "function",
        "name": "openCount",
        "inputs": [],
        "outputs": [
            {
                "name": "",
                "type": "uint256",
                "internalType": "uint256"
            }
        ],
        "stateMutability": "view"
    },
    {
        "type": "function",
        "name": "openOrders",
        "inputs": [
            {
                "name": "offset",
                "type": "uint256",
                "internalType": "uint256"
            },
            {
                "name": "limit",
                "type": "uint256",
                "internalType": "uint256"
            }
        ],
        "outputs": [
            {
                "name": "ids",
                "type": "bytes32[]",
                "internalType": "bytes32[]"
            },
            {
                "name": "list",
                "type": "tuple[]",
                "internalType": "struct RoMiddleEscrow.Order[]",
                "components": [
                    {
                        "name": "state",
                        "type": "uint8",
                        "internalType": "enum RoMiddleEscrow.State"
                    },
                    {
                        "name": "fillerSeen",
                        "type": "bool",
                        "internalType": "bool"
                    },
                    {
                        "name": "flagged",
                        "type": "bool",
                        "internalType": "bool"
                    },
                    {
                        "name": "warranty",
                        "type": "uint32",
                        "internalType": "uint32"
                    },
                    {
                        "name": "fundedAt",
                        "type": "uint64",
                        "internalType": "uint64"
                    },
                    {
                        "name": "deliveredAt",
                        "type": "uint64",
                        "internalType": "uint64"
                    },
                    {
                        "name": "lastObservedAt",
                        "type": "uint64",
                        "internalType": "uint64"
                    },
                    {
                        "name": "privateSince",
                        "type": "uint64",
                        "internalType": "uint64"
                    },
                    {
                        "name": "notDeliveredSince",
                        "type": "uint64",
                        "internalType": "uint64"
                    },
                    {
                        "name": "goneSince",
                        "type": "uint64",
                        "internalType": "uint64"
                    },
                    {
                        "name": "lastNoFillerAt",
                        "type": "uint64",
                        "internalType": "uint64"
                    },
                    {
                        "name": "token",
                        "type": "address",
                        "internalType": "address"
                    },
                    {
                        "name": "seller",
                        "type": "address",
                        "internalType": "address"
                    },
                    {
                        "name": "buyer",
                        "type": "address",
                        "internalType": "address"
                    },
                    {
                        "name": "price",
                        "type": "uint256",
                        "internalType": "uint256"
                    },
                    {
                        "name": "fee",
                        "type": "uint256",
                        "internalType": "uint256"
                    },
                    {
                        "name": "refundFee",
                        "type": "uint256",
                        "internalType": "uint256"
                    },
                    {
                        "name": "sellerRobloxId",
                        "type": "uint64",
                        "internalType": "uint64"
                    },
                    {
                        "name": "buyerRobloxId",
                        "type": "uint64",
                        "internalType": "uint64"
                    },
                    {
                        "name": "itemAssetId",
                        "type": "uint64",
                        "internalType": "uint64"
                    },
                    {
                        "name": "itemUaid",
                        "type": "uint64",
                        "internalType": "uint64"
                    },
                    {
                        "name": "fillerAssetId",
                        "type": "uint64",
                        "internalType": "uint64"
                    },
                    {
                        "name": "fillerUaid",
                        "type": "uint64",
                        "internalType": "uint64"
                    },
                    {
                        "name": "ref",
                        "type": "bytes32",
                        "internalType": "bytes32"
                    }
                ]
            }
        ],
        "stateMutability": "view"
    }
] as const;
