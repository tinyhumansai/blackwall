//go:build rehearsal

// The upgrade of the live program on a validator on this computer: its exact bytes at its real address,
// with accounts that it made itself. README.md says how to run it.
package main

import (
	"bytes"
	"encoding/binary"
	"errors"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/gagliardetto/solana-go"
	"github.com/gagliardetto/solana-go/rpc"
)

// liveCommit is what mainnet runs, says the record of its build.
const liveCommit = "a7eaf82fa4d876a78485e27c157f60924436c312"

// wealth is 100 million TINY, the most for a mint here.
const wealth = 100_000_000_000_000

// wallet is someone who uses the program.
type wallet struct {
	*rehearsal
	name string
	key  solana.PublicKey
	tiny solana.PublicKey
}

func (w wallet) do(what string, ixs ...solana.Instruction) error {
	return w.as(w.name).do(ctx, what, 330_000, ixs)
}

func (w wallet) must(what string, ixs ...solana.Instruction) {
	w.t.Helper()
	check(w.t, w.do(what, ixs...))
}

func (w wallet) call(name string, args []uint64, accounts ...*solana.AccountMeta) solana.Instruction {
	return solana.NewInstruction(w.p.program, accounts, numbers(name, args...))
}

// lock is the accounts of one lock.
type lockKeys struct {
	id                uint64
	nft, lock, holder solana.PublicKey
}

func (w wallet) mint(amount uint64) (l lockKeys) {
	w.t.Helper()
	clock, err := w.as(w.name).account(ctx, solana.SysVarClockPubkey)
	check(w.t, err)
	// Two locks of one second need two ids.
	l.id = binary.LittleEndian.Uint64(clock.Data.GetBinary()[32:])<<32 | uint64(time.Now().UnixNano())&0xffffffff
	l.nft, err = w.p.address([]byte("lock_nft"), w.key[:], binary.LittleEndian.AppendUint64(nil, l.id))
	check(w.t, err)
	l.lock, err = w.p.address([]byte("lock"), l.nft[:])
	check(w.t, err)
	l.holder = associated(w.key, l.nft)
	ram := associated(w.key, w.p.ramMint)
	w.must("minting", solana.NewInstruction(solana.SPLAssociatedTokenAccountProgramID, solana.AccountMetaSlice{
		solana.Meta(w.key).WRITE().SIGNER(), solana.Meta(ram).WRITE(), solana.Meta(w.key), solana.Meta(w.p.ramMint),
		solana.Meta(solana.SystemProgramID), solana.Meta(solana.Token2022ProgramID),
	}, []byte{1}), w.call("mint_ram", []uint64{l.id, amount, wealth},
		solana.Meta(w.key).WRITE().SIGNER(), solana.Meta(w.p.config()), solana.Meta(l.nft).WRITE(), solana.Meta(l.lock).WRITE(),
		solana.Meta(l.holder).WRITE(), solana.Meta(w.p.collection()).WRITE(), solana.Meta(tinyMint), solana.Meta(w.p.vault()).WRITE(),
		solana.Meta(w.tiny).WRITE(), solana.Meta(w.p.ramMint).WRITE(), solana.Meta(ram).WRITE(),
		solana.Meta(solana.Token2022ProgramID), solana.Meta(solana.Token2022ProgramID),
		solana.Meta(solana.SPLAssociatedTokenAccountProgramID), solana.Meta(solana.SystemProgramID)))
	return l
}

func (w wallet) burn(l lockKeys, amount uint64) error {
	return w.do("burning", w.call("burn_ram", []uint64{amount, 0},
		solana.Meta(w.key).SIGNER(), solana.Meta(w.p.config()), solana.Meta(l.lock).WRITE(), solana.Meta(l.nft), solana.Meta(l.holder),
		solana.Meta(w.p.ramMint).WRITE(), solana.Meta(associated(w.key, w.p.ramMint)).WRITE(), solana.Meta(solana.Token2022ProgramID)))
}

func (w wallet) unlock(l lockKeys) error {
	return w.do("unlocking", w.call("unlock", nil,
		solana.Meta(w.key).WRITE().SIGNER(), solana.Meta(w.p.config()), solana.Meta(l.lock).WRITE(), solana.Meta(l.nft).WRITE(),
		solana.Meta(l.holder).WRITE(), solana.Meta(tinyMint), solana.Meta(w.p.vault()).WRITE(), solana.Meta(w.tiny).WRITE(),
		solana.Meta(solana.Token2022ProgramID), solana.Meta(solana.Token2022ProgramID)))
}

func (w wallet) at(seed string, agent solana.PublicKey) solana.PublicKey {
	key, err := w.p.address([]byte(seed), w.key[:], agent[:])
	check(w.t, err)
	return key
}

func (w wallet) stake(agent solana.PublicKey, amount uint64) error {
	return w.do("staking", w.call("stake", []uint64{amount},
		solana.Meta(w.key).WRITE().SIGNER(), solana.Meta(agent), solana.Meta(w.p.config()).WRITE(), solana.Meta(w.at("stake", agent)).WRITE(),
		solana.Meta(w.p.ramMint), solana.Meta(w.p.ramVault()).WRITE(), solana.Meta(associated(w.key, w.p.ramMint)).WRITE(),
		solana.Meta(solana.Token2022ProgramID), solana.Meta(solana.SystemProgramID)))
}

func (w wallet) unstake(agent solana.PublicKey, amount uint64) error {
	return w.do("unstaking", w.call("unstake", []uint64{amount},
		solana.Meta(w.key).SIGNER(), solana.Meta(w.p.config()).WRITE(), solana.Meta(w.at("stake", agent)).WRITE()))
}

func (w wallet) withdraw(agent solana.PublicKey) error {
	return w.do("withdrawing", w.call("withdraw", nil,
		solana.Meta(w.key).WRITE().SIGNER(), solana.Meta(w.p.config()), solana.Meta(w.at("stake", agent)).WRITE(),
		solana.Meta(w.p.ramMint), solana.Meta(w.p.ramVault()).WRITE(), solana.Meta(associated(w.key, w.p.ramMint)).WRITE(),
		solana.Meta(solana.Token2022ProgramID)))
}

func (w wallet) move(from, to solana.PublicKey, amount uint64) error {
	before := w.at("arrival", from)
	if there, err := w.as(w.name).account(ctx, before); err != nil || there == nil {
		before = w.p.program // Stands for none.
	}
	return w.do("moving a stake", w.call("move_stake", []uint64{amount},
		solana.Meta(w.key).WRITE().SIGNER(), solana.Meta(to), solana.Meta(w.p.config()), solana.Meta(w.at("stake", from)).WRITE(),
		solana.Meta(before).WRITE(), solana.Meta(w.at("stake", to)).WRITE(), solana.Meta(w.at("arrival", to)).WRITE(),
		solana.Meta(solana.SystemProgramID)))
}

// ram is what the wallet holds, and what a position says: staked and pending.
func (w wallet) ram() uint64 {
	n, err := readVault(ctx, w.as(w.name), associated(w.key, w.p.ramMint), w.p.ramMint, w.key)
	check(w.t, err)
	return n
}

func (w wallet) position(agent solana.PublicKey) (staked, pending uint64) {
	a, err := w.as(w.name).account(ctx, w.at("stake", agent))
	check(w.t, err)
	if a == nil {
		return 0, 0
	}
	data := a.Data.GetBinary()
	return binary.LittleEndian.Uint64(data[72:]), binary.LittleEndian.Uint64(data[80:])
}

// everything reads all that the program made or holds, and the wallets' tokens.
func (r *rehearsal) everything(more ...solana.PublicKey) map[solana.PublicKey]savedAccount {
	c, all := r.as("deployer"), map[solana.PublicKey]savedAccount{}
	keep := func(key solana.PublicKey, a *rpc.Account) {
		all[key] = savedAccount{key, a.Owner, a.Lamports, a.Data.GetBinary()}
	}
	owned, err := c.rpc.GetProgramAccountsWithOpts(ctx, r.p.program, &rpc.GetProgramAccountsOpts{Commitment: rpc.CommitmentConfirmed})
	check(r.t, err)
	for _, a := range owned {
		keep(a.Pubkey, a.Account)
	}
	for _, key := range append(more, r.p.program, r.p.ramMint, r.p.vault(), r.p.ramVault(), r.p.collection(), tinyMint) {
		a, err := c.account(ctx, key)
		check(r.t, err)
		if a == nil {
			r.t.Fatalf("%s isn't there", key)
		}
		keep(key, a)
	}
	return all
}

func (r *rehearsal) same(before, after map[solana.PublicKey]savedAccount) {
	r.t.Helper()
	if len(before) != len(after) {
		r.t.Errorf("%d accounts before, %d after", len(before), len(after))
	}
	total := 0
	for key, a := range before {
		b := after[key]
		if a.owner != b.owner || a.lamports != b.lamports || !bytes.Equal(a.data, b.data) {
			r.t.Errorf("%s changed:\n%x\n%x", key, a.data, b.data)
		}
		total += len(a.data)
	}
	r.t.Logf("%d accounts with %d bytes are the same", len(before), total)
}

// checkout is a clean copy of a commit with the verified build that was made of it before.
func checkout(t *testing.T, dir, commit, build string) string {
	t.Helper()
	repo := filepath.Join(dir, "commit-"+commit[:7])
	if _, err := os.Stat(repo); err != nil {
		_, err := git(ctx, "..", "clone", "--quiet", "--no-hardlinks", ".", repo)
		check(t, err)
		_, err = git(ctx, repo, "checkout", "--quiet", "-B", "rehearsal", commit)
		check(t, err)
	}
	file, err := os.ReadFile(build)
	check(t, err)
	write(t, filepath.Join(repo, "target", "verified", commit, "staking.so"), file)
	return repo
}

func TestUpgradeRehearsal(t *testing.T) {
	live, next, commit := os.Getenv("LIVE_PROGRAM"), os.Getenv("NEW_PROGRAM"), os.Getenv("NEW_COMMIT")
	if live == "" || next == "" || commit == "" {
		t.Fatal("LIVE_PROGRAM and NEW_PROGRAM must be program files, and NEW_COMMIT the commit of the new one")
	}
	localPoll = 200 * time.Millisecond
	dir, err := filepath.Abs("../target/upgrade-rehearsal")
	check(t, err)
	r := &rehearsal{stage: &stage{t: t}, dir: dir, tools: os.Getenv("PUBLIC_PROGRAMS"), keys: map[string]solana.PrivateKey{}}
	for _, name := range []string{"deployer", "alice", "bob"} {
		key, err := solana.NewRandomPrivateKey()
		check(t, err)
		r.keys[name] = key
		write(t, filepath.Join(dir, name+".json"), []byte(sprintNumbers(key)))
	}
	old, newer := checkout(t, dir, liveCommit, live), checkout(t, dir, commit, next)
	r.repo = newer
	r.p, err = readProject(newer)
	check(t, err)
	r.program, r.authority = r.p.program, r.keys["deployer"].PublicKey()
	r.typed = r.program.String() + "\n"
	app := filepath.Join(dir, "_app") // Go doesn't look in there.
	for _, name := range []string{"ids.go", "ids.ts"} {
		write(t, filepath.Join(app, name), []byte(r.p.program.String()+" "+r.p.ramMint.String()+" "+r.p.ramSeed))
	}
	for _, args := range [][]string{{"init", "-q"}, {"add", "."}} {
		_, err = git(ctx, app, args...)
		check(t, err)
	}
	good := write(t, filepath.Join(dir, "rpc"), []byte(near+"/?api-key="+testKey))
	r.flags = map[string]string{
		"cluster": "localnet", "repo": old, "source": old, "gap": "0s", "lock": "none",
		"key": filepath.Join(dir, "deployer.json"), "rpc-file": good, "app": app,
	}
	r.site()

	mint, err := os.ReadFile(filepath.Join(newer, "program/tests/fork/mainnet/tiny_mint.bin"))
	check(t, err)
	first := []savedAccount{{tinyMint, solana.Token2022ProgramID, 1_000_000_000, mint}}
	people := map[string]wallet{}
	for i, name := range []string{"alice", "bob"} {
		w := wallet{r, name, r.keys[name].PublicKey(), solana.PublicKey{77, byte(i)}}
		people[name] = w
		first = append(first, savedAccount{w.key, solana.SystemProgramID, 1_000_000_000, nil},
			savedAccount{w.tiny, solana.Token2022ProgramID, 10_000_000, tokenData(tinyMint, w.key, wealth)})
	}
	var rules []string
	if os.Getenv("EXTEND") != "" {
		rules = []string{"--deactivate-feature", elfLength.String()}
	}
	start := func(accounts []savedAccount, program string) {
		r.start(accounts, append(rules, "--upgradeable-program", r.program.String(), program, r.authority.String())...)
	}

	// The live program, and what people did with it.
	start(first, live)
	r.must("initialize")
	r.must("publish")
	r.must("open")
	alice, bob := people["alice"], people["bob"]
	agents := [3]solana.PublicKey{r.keys["bob"].PublicKey(), {1}, {2}}
	const ram = 1_000_000
	whole, cooling := alice.mint(5*ram), alice.mint(1*ram)
	bobs := bob.mint(2 * ram)
	check(t, alice.burn(cooling, 1*ram))
	check(t, alice.stake(agents[0], 2*ram))
	check(t, alice.stake(agents[1], 1*ram))
	check(t, alice.unstake(agents[1], 1*ram/4))
	check(t, bob.stake(agents[1], 1*ram))
	check(t, bob.unstake(agents[1], 1*ram))
	if err := alice.move(agents[0], agents[1], ram); err == nil {
		t.Fatal("the live program can move a stake")
	}
	theirs := func() (all []solana.PublicKey) {
		for _, w := range people {
			all = append(all, w.key, w.tiny, associated(w.key, r.p.ramMint))
		}
		for _, l := range []lockKeys{whole, cooling, bobs} {
			all = append(all, l.nft)
			if a, _ := r.as("alice").account(ctx, l.holder); a != nil {
				all = append(all, l.holder)
			}
		}
		return all
	}
	before := r.everything(theirs()...)

	// The upgrade, stopped at every kind of transaction, and given up once.
	r.flags["repo"], r.flags["source"] = newer, newer
	was, err := os.ReadFile(live)
	check(t, err)
	becomes, err := os.ReadFile(next)
	check(t, err)
	r.flags["hash"] = codeHash(becomes)
	// The way back needs a build of what is live too. It has to be there before the upgrade.
	write(t, filepath.Join(newer, "target", "verified", liveCommit, "staking.so"), was)
	has := func() uint64 {
		n, err := r.as("deployer").lamports(ctx, r.authority)
		check(t, err)
		return n
	}
	code, err := codeAddress(r.program)
	check(t, err)
	held := func() uint64 {
		n, err := r.as("deployer").lamports(ctx, code)
		check(t, err)
		return n
	}
	if err := r.run("upgrade"); err == nil {
		t.Fatal("it upgrades while the site's server is too old")
	}
	r.answers["/api/ram"] = &answer{200, "application/json", "", `{"moves":false}`}
	r.dry("upgrade")
	t.Logf("%s", &r.out)
	stopped := func(after int64) {
		t.Helper()
		r.flags["rpc-file"] = keyFile(t, proxy(t, after), 0o600)
		err := r.run("upgrade", "-send")
		r.flags["rpc-file"] = good
		if !errors.Is(err, errRefused) {
			t.Fatalf("not stopped after %d: %v\n%s", after, err, &r.out)
		}
		t.Logf("stopped after %d transactions\n%s", after, &r.out)
		r.same(before, r.everything(theirs()...))
	}
	start1, code1 := has(), held()
	stopped(200)
	paid := start1 - has()
	r.must("refund")
	t.Logf("half an upload held %s, and giving it up cost %s in all", sol(int64(paid)), sol(int64(start1-has())))
	if lost := start1 - has(); lost > 10_000_000 {
		t.Errorf("giving up cost %d", lost)
	}
	r.must("refund")
	stopped(1)
	stopped(300)
	// The upload lands, and the next transaction doesn't go out.
	file, err := os.ReadFile(next)
	check(t, err)
	buffer, _ := bufferAddress(r.authority, file)
	for {
		time.Sleep(3 * time.Second) // What was sent before the stop still lands.
		missing, err := upload{chain: r.as("deployer")}.missing(ctx, buffer, file)
		check(t, err)
		if len(missing) == 0 {
			break
		}
		stopped(int64(len(missing)))
	}
	if rules != nil {
		stopped(1) // The account is longer, and the program is still the old one.
	}
	r.must("upgrade")
	r.must("upgrade")
	t.Logf("the upgrade cost %s: %s are in the code's account, the rest are fees",
		sol(int64(start1-has())), sol(int64(held())-int64(code1)))
	if a, err := r.as("deployer").account(ctx, buffer); err != nil || a != nil {
		t.Errorf("the buffer is still there: %v", err)
	}
	r.same(before, r.everything(theirs()...))
	start1 = has()
	r.must("publish")
	r.must("publish")
	t.Logf("publishing cost %s", sol(int64(start1-has())))
	r.must("summary")

	// The new program with the accounts of the old one.
	use := func(what string, err error, works bool) {
		t.Helper()
		if (err == nil) != works {
			t.Errorf("%s: %v", what, err)
		}
	}
	fresh := alice.mint(1 * ram)
	use("burning an old lock", alice.burn(whole, 1*ram), true)
	use("burning a new lock", alice.burn(fresh, 1*ram), true)
	use("unlocking too early", alice.unlock(cooling), false)
	use("staking more", bob.stake(agents[1], ram/2), true)
	use("staking for someone new", bob.stake(agents[2], ram/2), true)
	use("unstaking", alice.unstake(agents[0], ram/2), true)
	use("withdrawing too early", bob.withdraw(agents[1]), false)
	use("moving an old stake", alice.move(agents[0], agents[2], ram), true)
	for i, want := range [][2]uint64{{ram / 2, ram / 2}, {3 * ram / 4, ram / 4}, {ram, 0}} {
		if staked, pending := alice.position(agents[i]); staked != want[0] || pending != want[1] {
			t.Errorf("agent %d has %d and %d, want %d", i, staked, pending, want)
		}
	}
	if a, err := r.as("alice").account(ctx, alice.at("arrival", agents[2])); err != nil || a == nil {
		t.Errorf("no arrival: %v", err)
	}

	// A pause: nothing goes in or moves, and every way out is open.
	r.dry("pause")
	r.must("pause")
	r.must("pause")
	for what, err := range map[string]error{
		"staking while paused": alice.stake(agents[0], ram/4), "moving while paused": alice.move(agents[2], agents[0], ram/4),
	} {
		if err == nil || !strings.Contains(err.Error(), "Error Code: Paused") {
			t.Errorf("%s: %v", what, err)
		}
	}
	use("burning while paused", alice.burn(whole, ram/4), true)
	use("unstaking while paused", bob.unstake(agents[2], ram/4), true)
	r.must("unpause")
	use("staking after the pause", alice.stake(agents[0], ram/4), true)

	// Back to the old program, after RAM has moved.
	more := func() []solana.PublicKey { return append(theirs(), fresh.nft, fresh.holder) }
	moved := r.everything(more()...)
	goBack := []string{"-commit", liveCommit, "-hash", codeHash(was)}
	r.dry("upgrade", goBack...)
	t.Logf("%s", &r.out)
	if err := r.run("upgrade", append(goBack, "-send")...); err == nil {
		t.Fatal("it goes back after the address alone")
	}
	r.same(moved, r.everything(more()...))
	address := r.typed
	r.typed = address + codeHash(becomes)[:8] + "\n"
	start1, code1 = has(), held()
	r.must("upgrade", goBack...)
	r.typed = address
	r.same(moved, r.everything(more()...))
	r.must("publish", goBack...)
	t.Logf("going back returned %s in all, %s of it from the code's account", sol(int64(has())-int64(start1)), sol(int64(code1)-int64(held())))
	use("moving with the old program", alice.move(agents[2], agents[0], ram/4), false)
	use("staking with the old program", alice.stake(agents[0], ram/4), true)
	use("burning with the old program", alice.burn(whole, ram/4), true)
	// This RAM came with a move, and its Arrival is still there.
	use("unstaking moved RAM with the old program", alice.unstake(agents[2], ram), true)
	if staked, pending := alice.position(agents[2]); staked != 0 || pending != ram {
		t.Errorf("%d and %d after unstaking what moved", staked, pending)
	}
	returned := r.everything(more()...)

	// And forward again. The Arrival still says the same.
	r.must("upgrade")
	r.same(returned, r.everything(more()...))
	r.must("publish")
	use("moving again", alice.move(agents[0], agents[2], ram/2), true)

	// A validator can't wait a week. So what a program made goes to a new chain, with nothing changed but
	// the times it waits for.
	later := func(accounts map[solana.PublicKey]savedAccount, program string) {
		r.stop()
		past := uint64(time.Now().Unix() - 3600)
		kept := slices.Collect(maps.Values(accounts))
		kept = slices.DeleteFunc(kept, func(a savedAccount) bool { return a.key == r.program })
		for i, a := range kept {
			at := map[string]int{
				string(discriminator("account:Lock")):     len(a.data) - 9,
				string(discriminator("account:Position")): len(a.data) - 9,
			}[string(a.data[:min(8, len(a.data))])]
			if a.owner == r.program && at > 0 && binary.LittleEndian.Uint64(a.data[at:]) != 0 {
				kept[i].data = slices.Clone(a.data)
				binary.LittleEndian.PutUint64(kept[i].data[at:], past)
			}
		}
		start(kept, program)
	}
	// The old program pays out what moved.
	later(returned, live)
	had := alice.ram()
	use("withdrawing moved RAM with the old program", alice.withdraw(agents[2]), true)
	use("unlocking with the old program", alice.unlock(cooling), true)
	if alice.ram() != had+ram {
		t.Errorf("%s RAM came back", amount(alice.ram()-had))
	}
	if a, err := r.as("alice").account(ctx, alice.at("arrival", agents[2])); err != nil || a == nil {
		t.Errorf("the old program closed an Arrival: %v", err)
	}
	later(before, next)
	tiny := func(w wallet) uint64 {
		n, err := readVault(ctx, r.as(w.name), w.tiny, tinyMint, w.key)
		check(t, err)
		return n
	}
	hadTiny, hadRAM, bobRAM := tiny(alice), alice.ram(), bob.ram()
	use("unlocking an old lock", alice.unlock(cooling), true)
	use("withdrawing a part", alice.withdraw(agents[1]), true)
	use("withdrawing all", bob.withdraw(agents[1]), true)
	t.Logf("came back: %s TINY, %s and %s RAM", amount(tiny(alice)-hadTiny), amount(alice.ram()-hadRAM), amount(bob.ram()-bobRAM))
	if tiny(alice) <= hadTiny || alice.ram() != hadRAM+ram/4 || bob.ram() != bobRAM+ram {
		t.Error("the wrong amount came back")
	}
	if a, err := r.as("bob").account(ctx, bob.at("stake", agents[1])); err != nil || a != nil {
		t.Errorf("the empty position is still there: %v", err)
	}
	if staked, pending := alice.position(agents[1]); staked != 3*ram/4 || pending != 0 {
		t.Errorf("%d and %d are left", staked, pending)
	}
	use("everything else out", errors.Join(alice.unstake(agents[0], 2*ram), alice.unstake(agents[1], 3*ram/4), bob.burn(bobs, ram)), true)
}
