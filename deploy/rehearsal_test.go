//go:build rehearsal

// The whole launch on a validator on this computer, with throwaway addresses, the real programs
// around ours and TINY's real mint. README.md says how to run it. It keeps its folder, so that a
// second run doesn't build again.
package main

import (
	"bytes"
	"cmp"
	"encoding/base64"
	"encoding/binary"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/gagliardetto/solana-go"
	"github.com/gagliardetto/solana-go/rpc"
)

const (
	near    = "http://127.0.0.1:18899"
	fortune = 5_000_000_000_000 // 5 million TINY
)

type rehearsal struct {
	*stage
	dir, repo string
	p         project
	tools     string // Folder with the two public programs, built from their source.
	validator *exec.Cmd
	keys      map[string]solana.PrivateKey
}

func check(t *testing.T, err error) {
	t.Helper()
	if err != nil {
		t.Fatal(err)
	}
}

func write(t *testing.T, path string, data []byte) string {
	t.Helper()
	check(t, os.MkdirAll(filepath.Dir(path), 0o755))
	check(t, os.WriteFile(path, data, 0o600))
	return path
}

func newRehearsal(t *testing.T) *rehearsal {
	t.Helper()
	localPoll = 200 * time.Millisecond
	dir, err := filepath.Abs("../target/rehearsal")
	check(t, err)
	r := &rehearsal{stage: &stage{t: t, flags: map[string]string{}}, dir: dir, repo: filepath.Join(dir, "repo"), keys: map[string]solana.PrivateKey{}}
	if r.tools = os.Getenv("PUBLIC_PROGRAMS"); r.tools == "" {
		t.Fatal("PUBLIC_PROGRAMS must be a folder with spl_program_metadata.so and otter_verify.so")
	}
	for _, name := range []string{"deployer", "program", "user"} {
		path := filepath.Join(dir, name+".json")
		if _, err := os.Stat(path); err != nil {
			key, err := solana.NewRandomPrivateKey()
			check(t, err)
			write(t, path, []byte(sprintNumbers(key)))
		}
		key, err := readKey(path)
		check(t, err)
		r.keys[name] = key
	}
	r.program, r.authority = r.keys["program"].PublicKey(), r.keys["deployer"].PublicKey()
	r.typed = r.program.String() + "\n"
	r.flags = map[string]string{
		"cluster": "localnet", "repo": r.repo, "source": r.repo, "gap": "0s", "lock": "none",
		"key": filepath.Join(dir, "deployer.json"), "program-key": filepath.Join(dir, "program.json"),
		"rpc-file": write(t, filepath.Join(dir, "rpc"), []byte(near+"/?api-key="+testKey)), "app": filepath.Join(dir, "app"),
	}
	if _, err := os.Stat(r.repo); err != nil {
		_, err := git(ctx, "..", "clone", "--quiet", "--no-hardlinks", ".", r.repo)
		check(t, err)
		old, err := readProject(r.repo)
		check(t, err)
		ids := []byte(old.program.String() + " " + old.ramMint.String() + " " + old.ramSeed)
		write(t, filepath.Join(r.flags["app"], "ids.go"), ids)
		write(t, filepath.Join(r.flags["app"], "ids.ts"), ids)
		for _, args := range [][]string{{"init", "-q"}, {"add", "."}} {
			_, err = git(ctx, r.flags["app"], args...)
			check(t, err)
		}
		check(t, r.run("ids", "-program", r.program.String(), "-seed", "ram-rehearsal"))
		_, err = git(ctx, r.repo, "-c", "user.name=rehearsal", "-c", "user.email=rehearsal@example.com", "commit", "-qam", "throwaway addresses")
		check(t, err)
	}
	r.p, err = readProject(r.repo)
	check(t, err)
	return r
}

// site serves a site that is ready, for this program.
func (r *rehearsal) site() {
	web := siteWith(r.t, func(f map[string]*answer) { r.answers = f })
	launch{p: r.p, answers: r.answers}.serve(r.t)
	base := strings.TrimSuffix(web.project.ramURI, "/ram.json")
	for path, a := range r.answers {
		a.body = strings.ReplaceAll(a.body, base, home)
		if path == "/ram.json" || path == "/locks.json" {
			write(r.t, filepath.Join(web.files, path), []byte(a.body))
		}
	}
	r.flags["site"], r.flags["files"] = base, web.files
}

type savedAccount struct {
	key, owner solana.PublicKey
	lamports   uint64
	data       []byte
}

func (r *rehearsal) save(a savedAccount) string {
	text, err := json.Marshal(map[string]any{"pubkey": a.key.String(), "account": map[string]any{
		"lamports": a.lamports, "data": []string{base64.StdEncoding.EncodeToString(a.data), "base64"},
		"owner": a.owner.String(), "executable": false, "rentEpoch": 0, "space": len(a.data),
	}})
	check(r.t, err)
	return write(r.t, filepath.Join(r.dir, "accounts", a.key.String()+".json"), text)
}

// start starts a new chain with these accounts on it.
func (r *rehearsal) start(accounts []savedAccount, more ...string) {
	t := r.t
	token := filepath.Join(r.repo, "program/tests/fork/mainnet/token_2022.so")
	args := append([]string{"--reset", "--quiet", "--ledger", filepath.Join(r.dir, "ledger"), "--rpc-port", "18899", "--faucet-port", "19900",
		"--mint", r.authority.String(),
		"--bpf-program", solana.Token2022ProgramID.String(), token,
		"--bpf-program", metadata.String(), filepath.Join(r.tools, "spl_program_metadata.so"),
		"--bpf-program", verifier.String(), filepath.Join(r.tools, "otter_verify.so")}, more...)
	for _, a := range accounts {
		args = append(args, "--account", a.key.String(), r.save(a))
	}
	log, err := os.Create(filepath.Join(r.dir, "validator.log"))
	check(t, err)
	r.validator = exec.Command(cmp.Or(os.Getenv("TEST_VALIDATOR"), "solana-test-validator"), args...)
	r.validator.Stdout, r.validator.Stderr = log, log
	check(t, r.validator.Start())
	t.Cleanup(r.stop)
	for range 120 {
		time.Sleep(500 * time.Millisecond)
		if height, err := r.as("deployer").rpc.GetBlockHeight(ctx, rpc.CommitmentConfirmed); err == nil && height > 2 {
			return
		}
	}
	t.Fatal("the validator doesn't start: see validator.log")
}

func (r *rehearsal) stop() {
	if r.validator != nil {
		_ = r.validator.Process.Kill()
		_ = r.validator.Wait()
		r.validator = nil
	}
}

// as is the chain as one of the wallets uses it, without the tool's steps.
func (r *rehearsal) as(name string) *chain {
	client, _ := newClient(near, pace{tries: 3, wait: time.Second})
	return &chain{rpc: client, key: r.keys[name], price: 1000, sending: true, out: &r.out, poll: 200 * time.Millisecond, resend: time.Second}
}

// must does a step for real. It prints what the step says.
func (r *rehearsal) must(step string, more ...string) {
	r.t.Helper()
	err := r.run(step, append(more, "-send")...)
	r.t.Logf("%s\n%s", step, &r.out)
	check(r.t, err)
}

func (r *rehearsal) dry(step string, more ...string) {
	r.t.Helper()
	before, err := r.as("deployer").lamports(ctx, r.authority)
	check(r.t, err)
	check(r.t, r.run(step, more...))
	after, err := r.as("deployer").lamports(ctx, r.authority)
	check(r.t, err)
	if after != before || !strings.Contains(r.out.String(), "nothing was sent") {
		r.t.Errorf("%s as a dry run cost %d:\n%s", step, before-after, &r.out)
	}
}

// proxy is an RPC server that starts to refuse us after n transactions.
func proxy(t *testing.T, n int64) string {
	var sent atomic.Int64
	s := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, q *http.Request) {
		body, _ := io.ReadAll(q.Body)
		if bytes.Contains(body, []byte("sendTransaction")) && sent.Add(1) > n {
			w.WriteHeader(http.StatusForbidden)
			return
		}
		answer, err := http.Post(near, "application/json", bytes.NewReader(body))
		if err != nil {
			w.WriteHeader(http.StatusBadGateway)
			return
		}
		defer answer.Body.Close()
		w.Header().Set("Content-Type", "application/json")
		_, _ = io.Copy(w, answer.Body)
	}))
	t.Cleanup(s.Close)
	return s.URL
}

func associated(owner, mint solana.PublicKey) solana.PublicKey {
	key, _, _ := solana.FindProgramAddress([][]byte{owner[:], solana.Token2022ProgramID[:], mint[:]}, solana.SPLAssociatedTokenAccountProgramID)
	return key
}

func numbers(name string, values ...uint64) []byte {
	data := discriminator("global:" + name)
	for _, v := range values {
		data = binary.LittleEndian.AppendUint64(data, v)
	}
	return data
}

func TestRehearsal(t *testing.T) {
	r := newRehearsal(t)
	err := r.run("build")
	t.Logf("%s", &r.out)
	check(t, err)
	r.site()

	user := r.keys["user"].PublicKey()
	mint, err := os.ReadFile(filepath.Join(r.repo, "program/tests/fork/mainnet/tiny_mint.bin"))
	check(t, err)
	userTiny := savedAccount{solana.PublicKey{77}, solana.Token2022ProgramID, 10_000_000, tokenData(tinyMint, user, fortune)}
	r.start([]savedAccount{
		{tinyMint, solana.Token2022ProgramID, 1_000_000_000, mint}, userTiny,
		{user, solana.SystemProgramID, 1_000_000_000, nil},
	})

	// Here both builds are ours. For mainnet the hash has to come from another computer.
	commit, err := git(ctx, r.repo, "rev-parse", "HEAD")
	check(t, err)
	file, err := os.ReadFile(filepath.Join(r.repo, "target", "verified", commit, "staking.so"))
	check(t, err)
	r.flags["hash"] = codeHash(file)
	check(t, r.run("preflight"))
	r.dry("deploy")
	// The provider blocks us in the middle of the upload.
	good := r.flags["rpc-file"]
	r.flags["rpc-file"] = keyFile(t, proxy(t, 200), 0o600)
	if err := r.run("deploy", "-send"); !errors.Is(err, errRefused) {
		t.Fatalf("the upload went on: %v\n%s", err, &r.out)
	}
	t.Logf("deploy, blocked\n%s", &r.out)
	r.flags["rpc-file"] = good
	r.must("deploy")
	r.must("deploy")

	r.answers["/locks.json"].status = 404
	if err := r.run("initialize", "-send"); err == nil {
		t.Fatal("it made the token while the site isn't ready")
	}
	r.answers["/locks.json"].status = 200
	r.dry("initialize")
	r.must("initialize")

	id := func() uint64 {
		clock, err := r.as("user").account(ctx, solana.SysVarClockPubkey)
		check(t, err)
		return binary.LittleEndian.Uint64(clock.Data.GetBinary()[32:]) << 32
	}()
	idBytes := binary.LittleEndian.AppendUint64(nil, id)
	nft, err := r.p.address([]byte("lock_nft"), user[:], idBytes)
	check(t, err)
	lock, err := r.p.address([]byte("lock"), nft[:])
	check(t, err)
	userRAM, userNFT := associated(user, r.p.ramMint), associated(user, nft)
	mintRAM := []solana.Instruction{
		solana.NewInstruction(solana.SPLAssociatedTokenAccountProgramID, solana.AccountMetaSlice{
			solana.Meta(user).WRITE().SIGNER(), solana.Meta(userRAM).WRITE(), solana.Meta(user), solana.Meta(r.p.ramMint),
			solana.Meta(solana.SystemProgramID), solana.Meta(solana.Token2022ProgramID),
		}, []byte{1}),
		solana.NewInstruction(r.p.program, solana.AccountMetaSlice{
			solana.Meta(user).WRITE().SIGNER(), solana.Meta(r.p.config()), solana.Meta(nft).WRITE(), solana.Meta(lock).WRITE(),
			solana.Meta(userNFT).WRITE(), solana.Meta(r.p.collection()).WRITE(), solana.Meta(tinyMint), solana.Meta(r.p.vault()).WRITE(),
			solana.Meta(userTiny.key).WRITE(), solana.Meta(r.p.ramMint).WRITE(), solana.Meta(userRAM).WRITE(),
			solana.Meta(solana.Token2022ProgramID), solana.Meta(solana.Token2022ProgramID),
			solana.Meta(solana.SPLAssociatedTokenAccountProgramID), solana.Meta(solana.SystemProgramID),
		}, numbers("mint_ram", id, 1_000_000, 2_000_000_000_000)),
	}
	if err := r.as("user").do(ctx, "minting while it is paused", 330_000, mintRAM); err == nil {
		t.Fatal("anyone can mint before it opens")
	}

	r.dry("publish")
	r.must("publish")
	r.must("publish")
	r.dry("open")
	r.must("open")

	check(t, r.as("user").do(ctx, "minting 1 RAM", 330_000, mintRAM))
	tiny := func() uint64 {
		n, err := readVault(ctx, r.as("user"), userTiny.key, tinyMint, user)
		check(t, err)
		return n
	}
	paid := fortune - tiny()
	t.Logf("1 RAM locked %s TINY", amount(paid))
	burn := solana.NewInstruction(r.p.program, solana.AccountMetaSlice{
		solana.Meta(user).SIGNER(), solana.Meta(r.p.config()), solana.Meta(lock).WRITE(), solana.Meta(nft), solana.Meta(userNFT),
		solana.Meta(r.p.ramMint).WRITE(), solana.Meta(userRAM).WRITE(), solana.Meta(solana.Token2022ProgramID),
	}, numbers("burn_ram", 1_000_000, paid))
	check(t, r.as("user").do(ctx, "burning 1 RAM", 200_000, []solana.Instruction{burn}))
	unlock := []solana.Instruction{solana.NewInstruction(r.p.program, solana.AccountMetaSlice{
		solana.Meta(user).WRITE().SIGNER(), solana.Meta(r.p.config()), solana.Meta(lock).WRITE(), solana.Meta(nft).WRITE(),
		solana.Meta(userNFT).WRITE(), solana.Meta(tinyMint), solana.Meta(r.p.vault()).WRITE(), solana.Meta(userTiny.key).WRITE(),
		solana.Meta(solana.Token2022ProgramID), solana.Meta(solana.Token2022ProgramID),
	}, numbers("unlock"))}
	if err := r.as("user").do(ctx, "unlocking too early", 200_000, unlock); err == nil {
		t.Fatal("no cooldown")
	}
	r.must("summary")

	// A validator can't wait a week. So the same accounts go to a new chain, with nothing changed
	// but the time in the lock.
	var kept []savedAccount
	for _, key := range []solana.PublicKey{tinyMint, userTiny.key, user, r.p.config(), r.p.vault(), r.p.ramMint, r.p.ramVault(), r.p.collection(), nft, lock, userNFT, userRAM} {
		a, err := r.as("user").account(ctx, key)
		check(t, err)
		kept = append(kept, savedAccount{key, a.Owner, a.Lamports, a.Data.GetBinary()})
		if key == lock {
			data := kept[len(kept)-1].data
			at := len(data) - 9
			left := int64(binary.LittleEndian.Uint64(data[at:])) - time.Now().Unix()
			if left < 6*24*3600 || left > 8*24*3600 {
				t.Fatalf("the lock opens in %d seconds", left)
			}
			binary.LittleEndian.PutUint64(data[at:], uint64(time.Now().Unix()-3600))
		}
	}
	r.stop()
	commit, err = git(ctx, r.repo, "rev-parse", "HEAD")
	check(t, err)
	r.start(kept, "--upgradeable-program", r.program.String(), filepath.Join(r.repo, "target/verified", commit, "staking.so"), r.authority.String())
	check(t, r.as("user").do(ctx, "unlocking", 200_000, unlock))
	if tiny() != fortune {
		t.Errorf("%s TINY came back of %s", amount(tiny()), amount(fortune))
	}
	for _, key := range []solana.PublicKey{lock, nft, userNFT} {
		if a, err := r.as("user").account(ctx, key); err != nil || a != nil {
			t.Errorf("%s is still there: %v", key, err)
		}
	}
	t.Logf("%s", &r.out)
}
