package main

import (
	"bytes"
	"encoding/base64"
	"encoding/binary"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"sync"
	"testing"

	"github.com/gagliardetto/solana-go"
)

// fakeChain is a small RPC server that holds accounts, and does the few loader and system
// instructions the tool sends. The rehearsal runs the same steps on a real validator.
type fakeChain struct {
	t        *testing.T
	mu       sync.Mutex
	accounts map[solana.PublicKey]*fakeAccount
	// sent is every transaction that arrived, in order.
	sent []*solana.Transaction
	// landed holds the signatures of those that were done.
	landed map[string]bool
	// answer can refuse the n-th sending with an HTTP status, or lose it with -1.
	answer func(n int) int
	// fails makes every simulation fail with this text.
	fails string
	// expired makes every blockhash end at once, and nothing land.
	expired bool
	genesis solana.Hash
	address string
	height  uint64
	// hashes counts the blockhashes it gave.
	hashes int
	// slot goes up whenever someone asks for it. Programs are deployed in slot 7.
	slot uint64
	// waited is called when the tool asks for the slot, which it does just before it upgrades.
	waited func()
	// others does the instructions of any other program.
	others func(program solana.PublicKey, accounts solana.AccountMetaSlice, data []byte)
}

type fakeAccount struct {
	lamports uint64
	owner    solana.PublicKey
	data     []byte
}

func newFake(t *testing.T) (*fakeChain, string) {
	f := &fakeChain{t: t, accounts: map[solana.PublicKey]*fakeAccount{}, landed: map[string]bool{}, height: 100}
	server := httptest.NewServer(f)
	t.Cleanup(server.Close)
	f.address = server.URL + "/?api-key=" + testKey
	return f, f.address
}

func (f *fakeChain) account(key solana.PublicKey) *fakeAccount {
	if f.accounts[key] == nil {
		f.accounts[key] = &fakeAccount{owner: solana.SystemProgramID}
	}
	return f.accounts[key]
}

func (f *fakeChain) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	f.mu.Lock()
	defer f.mu.Unlock()
	body, _ := io.ReadAll(r.Body)
	var ask struct {
		ID     any
		Method string
		Params []json.RawMessage
	}
	if err := json.Unmarshal(body, &ask); err != nil {
		f.t.Error(err)
	}
	status, result := f.do(ask.Method, ask.Params)
	if status != 0 {
		http.Error(w, "no", status)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]any{"jsonrpc": "2.0", "id": ask.ID, "result": result})
}

func (f *fakeChain) do(method string, params []json.RawMessage) (int, any) {
	at := func(v any) any {
		return map[string]any{"context": map[string]any{"slot": 7}, "value": v}
	}
	switch method {
	case "getGenesisHash":
		return 0, f.genesis.String()
	case "getBalance":
		return 0, at(f.account(key(f.t, params[0])).lamports)
	case "getMinimumBalanceForRentExemption":
		var size uint64
		_ = json.Unmarshal(params[0], &size)
		return 0, rent(size)
	case "getSlot":
		f.slot++
		if f.waited != nil {
			f.waited()
		}
		return 0, f.slot
	case "getBlockHeight":
		return 0, f.height
	case "getLatestBlockhash":
		f.hashes++
		last := f.height + 150
		if f.expired {
			last = f.height - 1
		}
		return 0, at(map[string]any{"blockhash": solana.Hash{1, byte(f.hashes), byte(f.hashes >> 8)}.String(), "lastValidBlockHeight": last})
	case "getAccountInfo":
		a := f.accounts[key(f.t, params[0])]
		if a == nil || a.lamports == 0 {
			return 0, at(nil)
		}
		return 0, at(map[string]any{
			"lamports": a.lamports, "owner": a.owner.String(), "executable": false, "rentEpoch": 0,
			"data": []string{base64.StdEncoding.EncodeToString(a.data), "base64"},
		})
	case "getProgramAccounts":
		var ask struct {
			Filters []struct{ Memcmp struct{ Bytes solana.Base58 } }
		}
		_ = json.Unmarshal(params[1], &ask)
		found := []any{}
		for address, a := range f.accounts {
			if a.owner == key(f.t, params[0]) && len(ask.Filters) == 1 && bytes.HasPrefix(a.data, ask.Filters[0].Memcmp.Bytes) {
				found = append(found, map[string]any{"pubkey": address.String(), "account": map[string]any{
					"lamports": a.lamports, "owner": a.owner.String(), "executable": false, "rentEpoch": 0, "data": []string{"", "base64"},
				}})
			}
		}
		return 0, found
	case "simulateTransaction":
		f.unsigned(params)
		if f.fails != "" {
			return 0, at(map[string]any{"err": f.fails, "logs": []string{"Program log: " + f.fails}})
		}
		return 0, at(map[string]any{"err": nil, "logs": []string{}, "unitsConsumed": 1234})
	case "getSignatureStatuses":
		var signatures []string
		_ = json.Unmarshal(params[0], &signatures)
		values := make([]any, len(signatures))
		for i, s := range signatures {
			if f.landed[s] {
				values[i] = map[string]any{"slot": 7, "confirmations": nil, "err": nil, "confirmationStatus": "finalized"}
			}
		}
		return 0, at(values)
	case "sendTransaction":
		return f.send(params)
	}
	f.t.Errorf("the tool asked for %s", method)
	return http.StatusNotImplemented, nil
}

// unsigned complains about a signature in a simulation: whoever gets one can send the transaction.
func (f *fakeChain) unsigned(params []json.RawMessage) {
	var raw string
	var how struct{ SigVerify bool }
	_ = json.Unmarshal(params[0], &raw)
	_ = json.Unmarshal(params[1], &how)
	tx, err := solana.TransactionFromBase64(raw)
	if err != nil {
		f.t.Error(err)
		return
	}
	if len(tx.Signatures) != int(tx.Message.Header.NumRequiredSignatures) || how.SigVerify {
		f.t.Errorf("a simulation with %d signatures, checked: %t", len(tx.Signatures), how.SigVerify)
	}
	for _, signature := range tx.Signatures {
		if signature != (solana.Signature{}) {
			f.t.Error("a simulation is signed")
		}
	}
}

func (f *fakeChain) send(params []json.RawMessage) (int, any) {
	var raw string
	_ = json.Unmarshal(params[0], &raw)
	tx, err := solana.TransactionFromBase64(raw)
	if err != nil {
		f.t.Error(err)
		return 500, nil
	}
	if err := tx.VerifySignatures(); err != nil {
		f.t.Error(err)
	}
	wire, _ := tx.MarshalBinary()
	if len(wire) > 1232 {
		f.t.Errorf("a transaction of %d bytes", len(wire))
	}
	f.sent = append(f.sent, tx)
	status := 0
	if f.answer != nil {
		status = f.answer(len(f.sent))
	}
	if status > 0 {
		f.sent = f.sent[:len(f.sent)-1]
		return status, nil
	}
	// A transaction that is sent again after it was done does nothing.
	if signature := tx.Signatures[0].String(); status == 0 && !f.expired && !f.landed[signature] {
		f.landed[signature] = true
		for _, ix := range tx.Message.Instructions {
			program, _ := tx.Message.Program(ix.ProgramIDIndex)
			accounts, _ := ix.ResolveInstructionAccounts(&tx.Message)
			f.run(program, accounts, ix.Data)
		}
	}
	return 0, tx.Signatures[0].String()
}

// run does one instruction as the real programs do, as far as the tool relies on it.
func (f *fakeChain) run(program solana.PublicKey, a solana.AccountMetaSlice, data []byte) {
	number := func(at int) uint64 { return binary.LittleEndian.Uint64(data[at:]) }
	switch {
	case program == solana.SystemProgramID:
		switch binary.LittleEndian.Uint32(data) {
		case 1: // Assign
			f.account(a[0].PublicKey).owner = solana.PublicKeyFromBytes(data[4:36])
		case 2: // Transfer
			f.account(a[0].PublicKey).lamports -= number(4)
			f.account(a[1].PublicKey).lamports += number(4)
		case 8: // Allocate
			f.account(a[0].PublicKey).data = make([]byte, number(4))
		case 9: // AllocateWithSeed
			seed := 36 + 8 + int(number(36))
			f.account(a[0].PublicKey).data = make([]byte, number(seed))
			f.account(a[0].PublicKey).owner = solana.PublicKeyFromBytes(data[seed+8 : seed+40])
		}
	case program != loader:
		if f.others != nil {
			f.others(program, a, data)
		}
	default:
		switch binary.LittleEndian.Uint32(data) {
		case 0: // InitializeBuffer
			b := f.account(a[0].PublicKey)
			copy(b.data, append([]byte{1, 0, 0, 0, 1}, a[1].PublicKey[:]...))
		case 1: // Write
			copy(f.account(a[0].PublicKey).data[bufferHeader+binary.LittleEndian.Uint32(data[4:]):], data[16:])
		case 2: // DeployWithMaxDataLen
			payer, code, prog, buffer := a[0].PublicKey, a[1].PublicKey, a[2].PublicKey, a[3].PublicKey
			b := f.account(buffer)
			f.account(payer).lamports += b.lamports - rent(codeHeader+number(4))
			header := append([]byte{3, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 1}, a[7].PublicKey[:]...)
			full := append(header, b.data[bufferHeader:]...)
			f.accounts[code] = &fakeAccount{rent(codeHeader + number(4)), loader, full}
			copy(f.account(prog).data, append([]byte{2, 0, 0, 0}, code[:]...))
			delete(f.accounts, buffer)
		case 3: // Upgrade
			f.upgrade(a)
		case 5: // Close
			f.account(a[1].PublicKey).lamports += f.account(a[0].PublicKey).lamports
			delete(f.accounts, a[0].PublicKey)
		case 6: // ExtendProgram
			more, code := binary.LittleEndian.Uint32(data[4:]), f.deployable(a[0].PublicKey)
			if more < 10_240 {
				f.t.Errorf("extended by %d bytes", more)
			}
			code.data = append(code.data, make([]byte, more)...)
			f.account(a[3].PublicKey).lamports -= rent(uint64(len(code.data))) - code.lamports
			code.lamports = rent(uint64(len(code.data)))
		}
	}
}

// deployable is the code of a program, which the loader changes once in a slot. It takes the slot.
func (f *fakeChain) deployable(key solana.PublicKey) *fakeAccount {
	code := f.accounts[key]
	if last := binary.LittleEndian.Uint64(code.data[4:]); f.slot <= last {
		f.t.Errorf("deployed in slot %d and again in slot %d", last, f.slot)
	}
	// The next slots that the tool sees are the same one.
	f.slot += 3
	binary.LittleEndian.PutUint64(code.data[4:], f.slot)
	return code
}

// upgrade puts a buffer in a program's place. Since SIMD-0433 the account gets the new size too.
func (f *fakeChain) upgrade(a solana.AccountMetaSlice) {
	code, buffer := f.deployable(a[0].PublicKey), f.accounts[a[2].PublicKey]
	program, key := f.accounts[a[1].PublicKey], a[6].PublicKey
	if !bytes.Equal(program.data[4:], a[0].PublicKey[:]) || !a[6].IsSigner || !bytes.Equal(code.data[13:codeHeader], key[:]) ||
		!bytes.Equal(buffer.data[5:bufferHeader], key[:]) {
		f.t.Errorf("an upgrade with %v", a)
	}
	size := len(code.data)
	if f.accounts[elfLength] != nil {
		size = codeHeader + len(buffer.data) - bufferHeader
	} else if size-codeHeader < len(buffer.data)-bufferHeader {
		f.t.Error("the account is too small for the new code")
		return
	}
	full := make([]byte, size)
	copy(full, code.data[:codeHeader])
	copy(full[codeHeader:], buffer.data[bufferHeader:])
	f.account(a[3].PublicKey).lamports += buffer.lamports + code.lamports - rent(uint64(size))
	code.data, code.lamports = full, rent(uint64(size))
	delete(f.accounts, a[2].PublicKey)
}

func rent(size uint64) uint64 { return (size + 128) * 6960 }

func key(t *testing.T, raw json.RawMessage) solana.PublicKey {
	var text string
	if err := json.Unmarshal(raw, &text); err != nil {
		t.Error(err)
	}
	return solana.MustPublicKeyFromBase58(text)
}
