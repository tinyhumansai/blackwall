package main

import (
	"bytes"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/gagliardetto/solana-go"
)

// head is the commit that is checked out.
func (s *stage) head() string {
	commit, err := git(ctx, s.flags["repo"], "rev-parse", "HEAD")
	if err != nil {
		s.t.Fatal(err)
	}
	return commit
}

// refuses runs an upgrade that must send nothing, and say why.
func (s *stage) refuses(name, says string, more ...string) {
	s.t.Helper()
	sent, code := len(s.fake.sent), bytes.Clone(s.code().data)
	err := s.run("upgrade", append(more, "-send")...)
	if err == nil || !strings.Contains(err.Error(), says) || len(s.fake.sent) != sent || !bytes.Equal(s.code().data, code) {
		s.t.Errorf("%s: %v, %d sent", name, err, len(s.fake.sent)-sent)
	}
}

// ids changes the addresses in the repository and in the application.
func (s *stage) ids(program solana.PublicKey, seed string) {
	s.t.Helper()
	p, err := readProject(s.flags["repo"])
	if err != nil {
		s.t.Fatal(err)
	}
	if _, err := p.setIds(program, seed, s.flags["repo"], s.flags["app"]); err != nil {
		s.t.Fatal(err)
	}
}

// The checkout says one address and -commit another: calls to the program would all fail.
func TestTheAddressIsThatOfTheCommit(t *testing.T) {
	s, _ := newer(t, true)
	s.ids(solana.PublicKey{8}, "ram-other")
	other := s.program
	s.program = solana.PublicKey{8} // This build is right for its commit.
	s.commit(s.made(9500, true))
	s.program = other
	wrong, hash := s.head(), s.flags["hash"]
	s.ids(s.program, "ram-other")
	s.commit(s.made(9600, true))
	s.refuses("a commit with another address", "are checked out here", "-commit", wrong, "-hash", hash)

	s, _ = newer(t, true)
	s.ids(s.program, "ram-0ther")
	s.commit(bytes.Replace(s.made(9500, true), []byte("ram-other"), []byte("ram-0ther"), 1))
	s.refuses("another seed than the live RAM has", "RAM")

	for name, missing := range map[string][]byte{"address": s.program[:], "seed": []byte("ram-other")} {
		s, file := newer(t, true)
		if name == "address" {
			missing = s.program[:]
		}
		s.commit(bytes.Replace(file, missing, make([]byte, len(missing)), 1))
		s.refuses("a file without the "+name, name)
	}
}

func TestOnlyTheFileOfAnIndependentBuildGoesLive(t *testing.T) {
	s, file := newer(t, true)
	hash := s.flags["hash"]
	delete(s.flags, "hash")
	s.refuses("no hash", "-hash")
	s.refuses("another hash", "hash", "-hash", strings.Repeat("ab", 32))
	s.refuses("a part of the hash", "hash", "-hash", hash[:16])
	s.flags["hash"] = hash
	path := filepath.Join(s.flags["repo"], "target", "verified", s.head(), "staking.so")
	swapped := bytes.Clone(file)
	swapped[200]++
	if err := os.WriteFile(path, swapped, 0o644); err != nil {
		t.Fatal(err)
	}
	s.refuses("a swapped file", "hash")
	if err := os.WriteFile(path, file, 0o644); err != nil {
		t.Fatal(err)
	}
	if err := s.run("upgrade", "-send"); err != nil {
		t.Fatal(err)
	}
	said := s.out.String()
	if at := strings.Index(said, "Type that address"); at < 0 || !strings.Contains(said[at-200:at], hash) {
		t.Errorf("the hash isn't where the address is typed:\n%s", said)
	}

	s = newStage(t)
	for _, step := range []string{"preflight", "deploy"} {
		if err := s.run(step, "-send", "-hash", strings.Repeat("ab", 32)); err == nil || len(s.fake.sent) != 0 {
			t.Errorf("%s: %v", step, err)
		}
	}
}

// What is in the buffer goes live, so that is what counts at the end.
func TestTheBufferIsComparedOnceMoreBeforeTheUpgrade(t *testing.T) {
	s, file := newer(t, true)
	old := bytes.Clone(s.code().data)
	s.fake.waited = func() {
		if buffer := s.buffer(file); buffer != nil {
			buffer.data[bufferHeader+300]++
		}
	}
	if err := s.run("upgrade", "-send"); err == nil || !strings.Contains(err.Error(), "buffer") || !bytes.Equal(s.code().data, old) {
		t.Errorf("a changed buffer went live: %v", err)
	}
}

// back is a stage whose newer program is live, and the flags that put the old one back.
func back(t *testing.T) (*stage, []string) {
	t.Helper()
	s, _ := newer(t, true)
	first, err := git(ctx, s.flags["repo"], "rev-parse", "HEAD~1")
	if err != nil {
		t.Fatal(err)
	}
	for _, step := range []string{"upgrade", "publish"} {
		if err := s.run(step, "-send"); err != nil {
			t.Fatal(err)
		}
	}
	return s, []string{"-commit", first, "-hash", codeHash(s.made(3000, false))}
}

func TestGoingBackAsksASecondTime(t *testing.T) {
	s, flags := back(t)
	live := s.flags["hash"]
	s.refuses("only the address", "nothing was sent", flags...)
	if !strings.Contains(s.out.String(), "doesn't contain") {
		t.Errorf("it doesn't say why it asks:\n%s", &s.out)
	}
	address := s.typed
	s.typed = address + "yes\n"
	s.refuses("another answer", "nothing was sent", flags...)
	s.typed = address + live[:8] + "\n"
	before, held := s.sol(), s.code().lamports
	if err := s.run("upgrade", append(flags, "-send")...); err != nil {
		t.Fatalf("%v\n%s", err, &s.out)
	}
	if got := s.code().data[codeHeader:]; !bytes.Equal(got, s.made(3000, false)) || s.sol()+s.code().lamports != before+held {
		t.Errorf("%d bytes, and %d is lost", len(got), before+held-s.sol()-s.code().lamports)
	}
	if !strings.Contains(s.out.String(), "Never put back a server") {
		t.Errorf("it doesn't say what holds now:\n%s", &s.out)
	}
	s.typed = address
	if err := s.run("publish", append(flags, "-send")...); err != nil {
		t.Error(err)
	}
	// Forward again is an ordinary upgrade.
	if err := s.run("upgrade", "-send"); err != nil {
		t.Error(err)
	}
}

// If nothing says which commit is live, the tool can't tell that this one contains it.
func TestAnUnknownLiveCommitAsksASecondTime(t *testing.T) {
	s, _ := newer(t, true)
	delete(s.fake.accounts, recordAddress(s.authority, s.program))
	old, _ := git(ctx, s.flags["repo"], "rev-parse", "HEAD~1")
	if err := os.RemoveAll(filepath.Join(s.flags["repo"], "target", "verified", old)); err != nil {
		t.Fatal(err)
	}
	s.refuses("nobody knows what is live", "nothing was sent")
	s.typed += codeHash(s.made(3000, false))[:8] + "\n"
	if err := s.run("upgrade", "-send"); err != nil {
		t.Error(err)
	}
}

// A record of an earlier deployment says nothing about this one.
func TestAnOldRecordDoesNotSayWhatIsLive(t *testing.T) {
	s, _ := newer(t, true)
	old, _ := git(ctx, s.flags["repo"], "rev-parse", "HEAD~1")
	if err := os.RemoveAll(filepath.Join(s.flags["repo"], "target", "verified", old)); err != nil {
		t.Fatal(err)
	}
	if err := s.run("upgrade"); err != nil || !strings.Contains(s.out.String(), "contains "+old) {
		t.Errorf("the record isn't read: %v\n%s", err, &s.out)
	}
	s.code().data[4]++ // Deployed again since, in a later slot.
	s.refuses("an old record", "nothing was sent")
}

// Once the live program can move stakes, nothing about the site may hold up a repair.
func TestARepairDoesNotWaitForTheSite(t *testing.T) {
	for name, change := range map[string]func(*answer){
		"moves are on": func(a *answer) { a.body = `{"moves":true}` },
		"it is down":   func(a *answer) { a.status = 502 },
	} {
		s, _ := newer(t, true)
		if err := s.run("upgrade", "-send"); err != nil {
			t.Fatal(err)
		}
		change(s.answers["/api/ram"])
		file := s.commit(s.made(9100, true))
		if err := s.run("upgrade", "-send"); err != nil || !bytes.Equal(s.code().data[codeHeader:], file) {
			t.Errorf("%s: %v", name, err)
		}
	}
	// A program that can't move stakes needs nothing from the servers.
	s, _ := newer(t, true)
	s.answers["/api/ram"].status = 502
	s.commit(s.made(9100, false))
	if err := s.run("upgrade", "-send"); err != nil {
		t.Errorf("without moves: %v", err)
	}
}

func TestASiteThatIsDownHasToBeNamed(t *testing.T) {
	s, _ := newer(t, true)
	a := s.answers["/api/ram"]
	// A balancer or a limiter that refuses says nothing about the servers either.
	for _, status := range []int{502, 403, 429} {
		a.status = status
		s.refuses("a site that is down", "-site-down")
	}
	a.status = 200
	for name, body := range map[string]string{"too old": `{"supply":"0"}`, "moves on": `{"moves":true}`} {
		a.body = body
		s.refuses(name+", and called down", "/api/ram", "-site-down")
	}
	for _, status := range []int{502, 403, 429} {
		s, _ := newer(t, true)
		s.answers["/api/ram"].status = status
		if err := s.run("upgrade", "-send", "-site-down"); err != nil || !strings.Contains(s.out.String(), "When it is back") {
			t.Errorf("%d: %v\n%s", status, err, &s.out)
		}
	}
}

// A balancer gives every connection a server. On one connection it would be the same ten times.
func TestEveryQuestionIsANewConnection(t *testing.T) {
	from := map[string]bool{}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		from[r.RemoteAddr] = true
		_, _ = w.Write([]byte(`{"moves":false}`))
	}))
	defer server.Close()
	o := options{site: server.URL}
	if err := (site{client: o.web(), project: project{ramURI: home + "/ram.json"}}).readsMoves(ctx); err != nil || len(from) != asks {
		t.Errorf("%d connections, %v", len(from), err)
	}
}

func (s *stage) paused() bool {
	p, _ := readProject(s.flags["repo"])
	c, err := parseSettings(s.fake.accounts[p.config()].data)
	if err != nil {
		s.t.Fatal(err)
	}
	return c.paused
}

func TestPausingAndEndingIt(t *testing.T) {
	s := newStage(t)
	if err := s.run("pause", "-send"); err == nil || len(s.fake.sent) != 0 {
		t.Errorf("without a program: %v", err)
	}
	for _, step := range []string{"deploy", "initialize", "open"} {
		if err := s.run(step, "-send"); err != nil {
			t.Fatal(err)
		}
	}
	// In a hurry: no build, no site, and files that aren't committed.
	for _, name := range []string{"app", "files", "lock", "hash", "program-key"} {
		delete(s.flags, name)
	}
	_ = os.RemoveAll(filepath.Join(s.flags["repo"], "target"))
	_ = os.WriteFile(filepath.Join(s.flags["repo"], "README.md"), []byte("x"), 0o644)
	for _, step := range []string{"pause", "unpause"} {
		was, sent, typed := s.paused(), len(s.fake.sent), s.typed
		if err := s.run(step); err != nil || len(s.fake.sent) != sent || !strings.Contains(s.out.String(), "nothing was sent") {
			t.Errorf("%s as a dry run: %v", step, err)
		}
		s.typed = "yes\n"
		if err := s.run(step, "-send"); err == nil || len(s.fake.sent) != sent {
			t.Errorf("%s without the address: %v", step, err)
		}
		s.typed = typed
		if err := s.run(step, "-send"); err != nil || s.paused() == was || len(s.fake.sent) != sent+1 {
			t.Errorf("%s: %v\n%s", step, err, &s.out)
		}
		if err := s.run(step, "-send"); err != nil || len(s.fake.sent) != sent+1 {
			t.Errorf("%s a second time: %v", step, err)
		}
	}
	p, _ := readProject(s.flags["repo"])
	s.fake.accounts[p.config()].data[8]++
	sent := len(s.fake.sent)
	if err := s.run("pause", "-send"); err == nil || !strings.Contains(err.Error(), "authority") || len(s.fake.sent) != sent {
		t.Errorf("with another key: %v", err)
	}
}
