package main

import (
	"bytes"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/gagliardetto/solana-go"
)

// The made-up chain answers at once.
func init() { localPoll = time.Millisecond }

// stage is everything a run of the command needs, on a made-up chain and site.
type stage struct {
	t         *testing.T
	fake      *fakeChain
	flags     map[string]string
	program   solana.PublicKey
	authority solana.PublicKey
	answers   map[string]*answer
	typed     string
	person    bool
	out       bytes.Buffer
}

func newStage(t *testing.T) *stage {
	t.Helper()
	fake, endpoint := newFake(t)
	fake.genesis = solana.Hash{9}
	authority, _ := solana.NewRandomPrivateKey()
	programKey, _ := solana.NewRandomPrivateKey()
	fake.account(authority.PublicKey()).lamports = 100 * solana.LAMPORTS_PER_SOL
	s := &stage{t: t, fake: fake, program: programKey.PublicKey(), authority: authority.PublicKey(), typed: programKey.PublicKey().String() + "\n"}

	repo, appDir := folder(t, source()), folder(t, app())
	p, err := readProject(repo)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := p.setIds(s.program, "ram-other", repo, appDir); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(repo, ".git", "info", "exclude"), []byte("target\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, args := range [][]string{{"add", "."}, {"-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-qm", "x"}} {
		if _, err := git(ctx, repo, args...); err != nil {
			t.Fatal(err)
		}
	}
	commit, _ := git(ctx, repo, "rev-parse", "HEAD")
	made := filepath.Join(repo, "target", "verified", commit)
	if err := os.MkdirAll(made, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(made, "staking.so"), s.made(3000, false), 0o644); err != nil {
		t.Fatal(err)
	}

	l := launch{chain: &chain{key: authority}, fake: fake}
	web := siteWith(t, func(f map[string]*answer) { l.answers = f })
	l.p, _ = readProject(repo)
	s.answers = l.answers
	l.serve(t)
	// The descriptions point at the real address, as the program's constants do.
	base := strings.TrimSuffix(web.project.ramURI, "/ram.json")
	for path, a := range l.answers {
		a.body = strings.ReplaceAll(a.body, base, "https://blackwall.fund")
		if strings.HasSuffix(path, "s.json") || path == "/ram.json" {
			if err := os.WriteFile(filepath.Join(web.files, filepath.Base(path)), []byte(a.body), 0o644); err != nil {
				t.Fatal(err)
			}
		}
	}
	l.programs()
	s.flags = map[string]string{
		"cluster": "localnet", "repo": repo, "app": appDir, "files": web.files, "source": repo, "site": base, "lock": testLock,
		"rpc-file": keyFile(t, endpoint+"\n", 0o600), "gap": "0s",
		"key":         keyFile(t, sprintNumbers(authority), 0o600),
		"program-key": keyFile(t, sprintNumbers(programKey), 0o600),
		"hash":        codeHash(s.made(3000, false)),
	}
	return s
}

// made is a program file with what the tool looks for in one: the program's address, the seed of RAM
// and, if it can move stakes, the name of that instruction.
func (s *stage) made(size int, moves bool) []byte {
	file := testFile(size)
	at := copy(file[60:], s.program[:])
	at += copy(file[60+at:], "ram-other")
	if moves {
		copy(file[60+at:], "Instruction: MoveStake")
	}
	return file
}

func (s *stage) run(step string, more ...string) error {
	args := []string{step}
	for name, value := range s.flags {
		args = append(args, "-"+name, value)
	}
	s.out.Reset()
	err := run(ctx, append(args, more...), strings.NewReader(s.typed), s.person, &s.out)
	if said := s.out.String(); strings.Contains(said, testKey) || err != nil && strings.Contains(err.Error(), testKey) {
		s.t.Errorf("%s: it shows the RPC key: %v\n%s", step, err, said)
	}
	return err
}

func TestTheWholeLaunch(t *testing.T) {
	s := newStage(t)
	if err := s.run("preflight"); err != nil {
		t.Fatal(err)
	}
	for _, step := range []string{"deploy", "initialize", "publish", "open"} {
		sent := len(s.fake.sent)
		if err := s.run(step); err != nil || len(s.fake.sent) != sent {
			t.Fatalf("%s as a dry run: %v, %d sent", step, err, len(s.fake.sent)-sent)
		}
		if !strings.Contains(s.out.String(), "nothing was sent") {
			t.Errorf("%s doesn't say that it was a dry run:\n%s", step, &s.out)
		}
		typed := s.typed
		s.typed = "yes\n"
		if err := s.run(step, "-send"); err == nil || len(s.fake.sent) != sent {
			t.Fatalf("%s went on without the address: %v", step, err)
		}
		s.typed = typed
		if err := s.run(step, "-send"); err != nil || len(s.fake.sent) == sent {
			t.Fatalf("%s: %v\n%s", step, err, &s.out)
		}
		sent = len(s.fake.sent)
		if err := s.run(step, "-send"); err != nil || len(s.fake.sent) != sent {
			t.Fatalf("%s a second time: %v, %d sent", step, err, len(s.fake.sent)-sent)
		}
	}
	if err := s.run("summary"); err != nil {
		t.Fatal(err)
	}
	for _, want := range []string{s.program.String(), codeHash(s.made(3000, false)), "initialize and pause", "opening", "paused false", "SOL"} {
		if !strings.Contains(s.out.String(), want) {
			t.Errorf("the summary lacks %q:\n%s", want, &s.out)
		}
	}
	for _, tx := range s.fake.sent[len(s.fake.sent)-1:] {
		if !strings.Contains(s.out.String(), tx.Signatures[0].String()) {
			t.Error("the summary lacks a transaction")
		}
	}
}

// Nothing may be uploaded when one of these is wrong.
func TestTheDeploymentStopsBeforeItCostsAnything(t *testing.T) {
	for name, c := range map[string]struct {
		change func(s *stage)
		says   string
	}{
		"too little SOL": {func(s *stage) { s.fake.accounts[s.authority].lamports = 1000 }, "SOL"},
		"the site":       {func(s *stage) { s.answers["/locks.json"].status = 404 }, "locks.json"},
		"a changed file": {func(s *stage) {
			_ = os.WriteFile(filepath.Join(s.flags["repo"], "README.md"), []byte("x"), 0o644)
		}, "README.md"},
		"another id in the application": {func(s *stage) {
			_ = os.WriteFile(filepath.Join(s.flags["app"], "a/chain.go"), []byte(testProgram), 0o644)
		}, "application"},
		"another program key": {func(s *stage) { s.flags["program-key"] = s.flags["key"] }, "program"},
		"an open key file":    {func(s *stage) { _ = os.Chmod(s.flags["key"], 0o644) }, "chmod"},
		"an open RPC file":    {func(s *stage) { _ = os.Chmod(s.flags["rpc-file"], 0o644) }, "chmod"},
		"no build":            {func(s *stage) { _ = os.RemoveAll(filepath.Join(s.flags["repo"], "target")) }, "build"},
		"really mainnet":      {func(s *stage) { s.fake.genesis = mainnet }, "genesis"},
		"no application":      {func(s *stage) { delete(s.flags, "app") }, "-app"},
	} {
		s := newStage(t)
		c.change(s)
		err := s.run("deploy", "-send")
		if err == nil || !strings.Contains(err.Error(), c.says) || len(s.fake.sent) != 0 {
			t.Errorf("%s: %v, %d sent", name, err, len(s.fake.sent))
		}
	}
}

func TestWhereItMaySendTo(t *testing.T) {
	mainnet := solana.MustHashFromBase58("5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d")
	for name, c := range map[string]struct {
		cluster, endpoint, site string
		person, works           bool
	}{
		"mainnet":                     {"mainnet", "https://rpc.example.com/v2/" + testKey, "", true, true},
		"mainnet, not a person":       {"mainnet", "https://rpc.example.com/v2/" + testKey, "", false, false},
		"mainnet without encryption":  {"mainnet", "http://rpc.example.com/v2/" + testKey, "", true, false},
		"mainnet with a made-up site": {"mainnet", "https://rpc.example.com/v2/" + testKey, "http://127.0.0.1:1", true, false},
		"localnet":                    {"localnet", "http://127.0.0.1:8899", "http://127.0.0.1:1", false, true},
		"localnet far away":           {"localnet", "https://rpc.example.com/v2/" + testKey, "", false, false},
		"localnet, looks near":        {"localnet", "http://127.0.0.1.example.com/" + testKey, "", false, false},
		"devnet":                      {"devnet", "https://rpc.example.com/v2/" + testKey, "", true, false},
		"no address":                  {"mainnet", testKey + "\x7f://", "", true, false},
	} {
		o := options{cluster: c.cluster, site: c.site, send: true, rpcFile: keyFile(t, c.endpoint, 0o600)}
		_, err := o.endpoint(c.person)
		if (err == nil) != c.works {
			t.Errorf("%s: %v", name, err)
		}
		if err != nil && strings.Contains(err.Error(), testKey) {
			t.Errorf("%s: it shows the key: %v", name, err)
		}
	}
	for cluster, genesis := range map[string]solana.Hash{"mainnet": {9}, "localnet": mainnet} {
		if err := (options{cluster: cluster}).rightChain(genesis); err == nil {
			t.Errorf("%s took %s", cluster, genesis)
		}
	}
	if err := (options{cluster: "mainnet"}).rightChain(mainnet); err != nil {
		t.Error(err)
	}
}

func TestStepsThatDoNotExist(t *testing.T) {
	for _, args := range [][]string{nil, {"deplyo"}, {"-send"}, {"open", "-sned"}, {"open", "close"}} {
		if err := run(ctx, args, strings.NewReader(""), true, &bytes.Buffer{}); err == nil || errors.Is(err, errDryRun) {
			t.Errorf("%v: %v", args, err)
		}
	}
}

// The address to type is the one that is closed, not the new program's.
func TestRetiringAsksForTheOldAddress(t *testing.T) {
	s, old := newStage(t), solana.MustPublicKeyFromBase58(testProgram)
	code, _ := codeAddress(old)
	s.fake.accounts[old] = &fakeAccount{1, loader, make([]byte, programSize)}
	s.fake.accounts[code] = &fakeAccount{5, loader, append(append([]byte{3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1}, s.authority[:]...), 1)}
	if err := s.run("retire", "-send", "-retired", testProgram); err == nil || len(s.fake.sent) != 0 {
		t.Errorf("the new address closed the old program: %v", err)
	}
	s.typed = testProgram
	if err := s.run("retire", "-send", "-retired", testProgram); err != nil || s.fake.accounts[code] != nil {
		t.Errorf("%v\n%s", err, &s.out)
	}

	s = newStage(t)
	s.typed = testProgram
	if err := s.run("deploy", "-send", "-retired", testProgram); err == nil || len(s.fake.sent) != 0 {
		t.Errorf("the old address deployed the new program: %v", err)
	}
}
