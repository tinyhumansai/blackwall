package main

import (
	"bytes"
	"image"
	"image/png"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/gagliardetto/solana-go"
)

// file is one answer of the made-up site.
type answer struct {
	status     int
	kind, open string
	body       string
}

func picture(size int) string {
	var b bytes.Buffer
	_ = png.Encode(&b, image.NewRGBA(image.Rect(0, 0, size, size)))
	return b.String()
}

const testLock = "75jJAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAcVLx"

// readySite is a site that has everything. address is where it runs.
func readySite(address string) map[string]*answer {
	data := func(name, image string) string {
		return `{"name":"` + name + `","image":"` + address + image + `"}`
	}
	return map[string]*answer{
		"/ram.json":                    {200, "application/json", "*", data("RAM", "/ram-stick.png")},
		"/ram-stick.png":               {200, "image/png", "*", picture(2)},
		"/locks.json":                  {200, "application/json", "*", data("RAM Locks", "/ram-locks.png")},
		"/ram-locks.png":               {200, "image/png", "*", picture(3)},
		"/locks/" + testLock + ".json": {200, "application/json; charset=utf-8", "*", data("RAM Lock 75jJ…cVLx", "/ram-lock.png")},
		"/ram-lock.png":                {200, "image/png", "*", picture(4)},
	}
}

// siteWith serves a ready site after a change, and the files it was made from.
func siteWith(t *testing.T, change func(map[string]*answer)) site {
	t.Helper()
	var files map[string]*answer
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		a := files[r.URL.Path]
		if a == nil {
			a = &answer{404, "text/plain", "", "not found"}
			if strings.HasPrefix(r.URL.Path, "/locks/") {
				a = &answer{404, "application/json", "*", `{"error":"not_found"}`}
			}
		}
		w.Header().Set("Content-Type", a.kind)
		if a.open != "" {
			w.Header().Set("Access-Control-Allow-Origin", a.open)
		}
		if a.status == 301 {
			w.Header().Set("Location", "/elsewhere.png")
		}
		w.WriteHeader(a.status)
		if r.Method != http.MethodHead {
			_, _ = w.Write([]byte(a.body))
		}
	}))
	t.Cleanup(server.Close)
	files = readySite(server.URL)
	dir := t.TempDir()
	for _, name := range []string{"ram.json", "ram-stick.png", "locks.json", "ram-locks.png"} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(files["/"+name].body), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	change(files)
	p := project{ramName: "RAM", ramURI: server.URL + "/ram.json", locksName: "RAM Locks", locksURI: server.URL + "/locks.json"}
	return site{client: server.Client(), project: p, files: dir, lock: testLock}
}

func TestASiteThatIsReady(t *testing.T) {
	s := siteWith(t, func(map[string]*answer) {})
	if err := s.ready(ctx); err != nil {
		t.Fatal(err)
	}
}

// Trackers read these once and keep them, so each of them has to stop the token.
func TestASiteThatIsNotReadyStopsTheToken(t *testing.T) {
	for _, path := range []string{"/ram.json", "/ram-stick.png", "/locks.json", "/ram-locks.png", "/locks/" + testLock + ".json", "/ram-lock.png"} {
		for name, change := range map[string]func(*answer){
			"missing":        func(a *answer) { a.status = 404 },
			"moved":          func(a *answer) { a.status = 301 },
			"broken":         func(a *answer) { a.status = 500 },
			"the wrong type": func(a *answer) { a.kind = "text/html" },
			"not open":       func(a *answer) { a.open = "" },
			"open to one":    func(a *answer) { a.open = "https://example.com" },
			"empty":          func(a *answer) { a.body = "" },
			"a web page":     func(a *answer) { a.body = "<html>" },
		} {
			s := siteWith(t, func(files map[string]*answer) { change(files[path]) })
			if err := s.ready(ctx); err == nil {
				t.Errorf("%s %s: ready", path, name)
			}
		}
	}
}

func TestTheSiteHasToServeOurFiles(t *testing.T) {
	for name, change := range map[string]func(map[string]*answer){
		"an old picture":  func(f map[string]*answer) { f["/ram-stick.png"].body = picture(9) },
		"an old text":     func(f map[string]*answer) { f["/ram.json"].body += " " },
		"an old group":    func(f map[string]*answer) { f["/locks.json"].body += " " },
		"another picture": func(f map[string]*answer) { f["/ram-locks.png"].body = picture(9) },
		"another name": func(f map[string]*answer) {
			a := f["/locks/"+testLock+".json"]
			a.body = strings.ReplaceAll(a.body, "/ram-lock.png", "/gone.png")
		},
		"a picture elsewhere": func(f map[string]*answer) {
			f["/locks/"+testLock+".json"].body = `{"name":"x","image":"https://example.invalid/a.png"}`
		},
	} {
		if err := siteWith(t, change).ready(ctx); err == nil {
			t.Errorf("%s: ready", name)
		}
	}
}

func TestWithoutAnyLockTheAddressStillHasToAnswer(t *testing.T) {
	s := siteWith(t, func(map[string]*answer) {})
	s.lock = "none"
	if err := s.ready(ctx); err != nil {
		t.Error(err)
	}
	s.lock = ""
	if err := s.ready(ctx); err == nil {
		t.Error("nobody said that there is no lock")
	}
	made := "/locks/" + noLock + ".json"
	for _, a := range []*answer{{404, "text/html", "*", ""}, {404, "application/json", "", ""}, {500, "application/json", "*", ""}} {
		s := siteWith(t, func(f map[string]*answer) { f[made] = a })
		s.lock = "none"
		if err := s.ready(ctx); err == nil {
			t.Errorf("%+v: ready", a)
		}
	}
}

// What people use has to be the program that opens: the pages, and the server behind them.
func TestTheLiveSiteHasToUseTheNewAddresses(t *testing.T) {
	program, mint := solana.MustPublicKeyFromBase58(testProgram), solana.MustPublicKeyFromBase58(testMint)
	withdraw := func(program, mint solana.PublicKey) string {
		owner := solana.PublicKey{1}
		tx, err := solana.NewTransaction([]solana.Instruction{solana.NewInstruction(program,
			solana.AccountMetaSlice{solana.Meta(owner).SIGNER(), solana.Meta(mint)}, []byte{1})}, solana.Hash{}, solana.TransactionPayer(owner))
		if err != nil {
			t.Fatal(err)
		}
		return `{"transaction":"` + tx.MustToBase64() + `"}`
	}
	pages := "STAKING = \"" + testProgram + "\" RAM = " + testMint
	for name, c := range map[string]struct {
		pages, api string
		works      bool
	}{
		"all new":         {pages, withdraw(program, mint), true},
		"old pages":       {"something else", withdraw(program, mint), false},
		"pages lack mint": {testProgram, withdraw(program, mint), false},
		"old server":      {pages, withdraw(solana.PublicKey{7}, mint), false},
		"old mint":        {pages, withdraw(program, solana.PublicKey{8}), false},
		"no server":       {pages, `{"error":"staking_unavailable"}`, false},
	} {
		s := siteWith(t, func(f map[string]*answer) {
			f["/llms.txt"] = &answer{200, "text/plain", "", c.pages}
			f["/api/withdraw"] = &answer{200, "application/json", "", c.api}
		})
		s.project.program, s.project.ramMint = program, mint
		if err := s.serves(ctx, solana.PublicKey{1}); (err == nil) != c.works {
			t.Errorf("%s: %v", name, err)
		}
	}
}
