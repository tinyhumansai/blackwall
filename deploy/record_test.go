package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/gagliardetto/solana-go"
)

const testCommit = "0123456789abcdef0123456789abcdef01234567"

// recording gives a launch's chain the program that keeps the records.
func recording(l launch) solana.PublicKey {
	address := recordAddress(l.key.PublicKey(), l.p.program)
	l.fake.others = func(program solana.PublicKey, a solana.AccountMetaSlice, data []byte) {
		if program != verifier {
			return
		}
		body := append([]byte{206, 101, 194, 136, 135, 113, 115, 12}, a[2].PublicKey[:]...)
		body = append(append(body, a[1].PublicKey[:]...), data[8:]...)
		l.fake.accounts[a[0].PublicKey] = &fakeAccount{rent(200), verifier, append(body, 255)}
	}
	return address
}

func TestTheRecordSaysHowToBuildIt(t *testing.T) {
	l := newLaunch(t)
	address := recording(l)
	write := func(commit string) error {
		return writeRecord(ctx, l.chain, l.p.program, "https://example.com/r", commit)
	}
	if err := write(testCommit); err != nil {
		t.Fatal(err)
	}
	data := l.fake.accounts[address].data
	r, err := parseRecord(data)
	if err != nil {
		t.Fatal(err)
	}
	if r.url != "https://example.com/r" || r.commit != testCommit || strings.Join(r.args, " ") != "--library-name staking --arch v3" || r.slot != 7 {
		t.Errorf("%+v", r)
	}
	sent := len(l.fake.sent)
	if err := write(testCommit); err != nil || len(l.fake.sent) != sent {
		t.Errorf("a second time: %v", err)
	}
	if err := write(strings.Repeat("a", 40)); err != nil || len(l.fake.sent) != sent+1 {
		t.Errorf("another commit: %v", err)
	}
	last := l.fake.sent[sent]
	if got := last.Message.Instructions[2].Data[:8]; !bytes.Equal(got, []byte{219, 200, 88, 176, 158, 63, 253, 127}) {
		t.Errorf("it didn't update the record: %v", got)
	}
	for end := range len(data) - 1 {
		if _, err := parseRecord(data[:end]); err == nil {
			t.Fatalf("read a record of %d bytes", end)
		}
	}
}

// server plays verify.osec.io: jobs go through these states.
func remoteServer(t *testing.T, post int, status string, states ...string) (remote, *[]string) {
	t.Helper()
	var asked []string
	s := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		body, _ := io.ReadAll(r.Body)
		asked = append(asked, r.Method+" "+r.URL.Path+" "+string(body))
		switch {
		case r.Method == http.MethodPost:
			w.WriteHeader(post)
			_, _ = io.WriteString(w, `{"status":"in_progress","message":"m","request_id":"job-1"}`)
		case strings.HasPrefix(r.URL.Path, "/job/"):
			state := states[0]
			if len(states) > 1 {
				states = states[1:]
			}
			_, _ = io.WriteString(w, `{"status":"`+state+`","message":"m"}`)
		default:
			_, _ = io.WriteString(w, status)
		}
	}))
	t.Cleanup(s.Close)
	return remote{client: s.Client(), base: s.URL, poll: time.Millisecond, out: io.Discard}, &asked
}

func TestTheRemoteBuildHasToGiveOurHash(t *testing.T) {
	program, signer := solana.MustPublicKeyFromBase58(testProgram), solana.PublicKey{2}
	yes := `{"is_verified":true,"on_chain_hash":"abc","executable_hash":"abc","commit":"` + testCommit + `"}`
	for name, c := range map[string]struct {
		post   int
		status string
		states []string
		works  bool
	}{
		"it works":        {200, yes, []string{"in_progress", "completed"}, true},
		"already running": {409, yes, []string{"completed"}, true},
		"the job failed":  {200, `{"is_verified":false}`, []string{"failed"}, false},
		"another hash":    {200, strings.ReplaceAll(yes, "abc", "def"), []string{"completed"}, false},
		"not verified":    {200, strings.ReplaceAll(yes, "true", "false"), []string{"completed"}, false},
		"refused":         {400, yes, []string{"completed"}, false},
	} {
		r, asked := remoteServer(t, c.post, c.status, c.states...)
		err := r.verify(ctx, program, signer, "abc")
		if (err == nil) != c.works {
			t.Errorf("%s: %v", name, err)
		}
		var ask map[string]string
		if err := json.Unmarshal([]byte(strings.SplitN((*asked)[0], " ", 3)[2]), &ask); err != nil || len(ask) != 4 ||
			ask["program_id"] != testProgram || ask["signer"] != signer.String() {
			t.Errorf("%s: asked %v", name, *asked)
		}
	}
	r, _ := remoteServer(t, 200, yes, "in_progress")
	r.limit = 20 * time.Millisecond
	if err := r.verify(ctx, program, signer, "abc"); !errors.Is(err, errStillBuilding) {
		t.Errorf("a slow job: %v", err)
	}
}
