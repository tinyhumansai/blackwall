package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"image"
	_ "image/jpeg" // Kinds of picture that image.DecodeConfig knows.
	_ "image/png"
	"io"
	"mime"
	"net/http"
	"net/url"
	"os"
	"path"
	"path/filepath"
	"strings"

	"github.com/gagliardetto/solana-go"
)

// noLock is an address that no lock's NFT can have.
const noLock = "11111111111111111111111111111111"

// site is the live website, which the token's metadata points at.
type site struct {
	client  *http.Client
	project project
	// files is the folder with what the site should serve: the JSON files and pictures.
	files string
	// lock is the NFT of a lock that the site knows, or "none" if there isn't one yet.
	lock string
}

// ready checks everything that wallets and trackers read once the token exists. They read it
// once and keep it, so nothing may be missing or old at that moment.
func (s site) ready(ctx context.Context) error {
	base, err := url.Parse(s.project.ramURI)
	if err != nil {
		return err
	}
	base.Path = ""
	return errors.Join(
		s.described(ctx, s.project.ramURI, s.project.ramName),
		s.described(ctx, s.project.locksURI, s.project.locksName),
		s.lockAnswers(ctx, base.String()),
	)
}

// described checks a JSON file of ours and the picture that it names.
func (s site) described(ctx context.Context, address, name string) error {
	body, err := s.open(ctx, address, http.StatusOK, "application/json")
	if err != nil {
		return err
	}
	if err := s.isOurs(address, body); err != nil {
		return err
	}
	picture, err := s.pictureIn(address, body, name)
	if err != nil {
		return err
	}
	body, err = s.picture(ctx, picture)
	if err != nil {
		return err
	}
	return s.isOurs(picture, body)
}

// pictureIn reads the address of the picture out of a token's description.
func (s site) pictureIn(address string, body []byte, name string) (string, error) {
	var about struct{ Name, Image string }
	if err := json.Unmarshal(body, &about); err != nil {
		return "", fmt.Errorf("%s isn't JSON: %w", address, err)
	}
	if name != "" && about.Name != name {
		return "", fmt.Errorf("%s is about %q, not %q", address, about.Name, name)
	}
	here, err := url.Parse(address)
	if err != nil {
		return "", err
	}
	there, err := url.Parse(about.Image)
	if err != nil || there.Scheme != here.Scheme || there.Host != here.Host || there.Path == "" {
		return "", fmt.Errorf("%s has its picture somewhere else: %q", address, about.Image)
	}
	return about.Image, nil
}

func (s site) picture(ctx context.Context, address string) ([]byte, error) {
	body, err := s.open(ctx, address, http.StatusOK, "image/png", "image/jpeg")
	if err != nil {
		return nil, err
	}
	if _, _, err := image.DecodeConfig(bytes.NewReader(body)); err != nil {
		return nil, fmt.Errorf("%s isn't a picture: %w", address, err)
	}
	return body, nil
}

// lockAnswers checks the address that every lock's NFT points at.
func (s site) lockAnswers(ctx context.Context, base string) error {
	switch s.lock {
	case "":
		return errors.New(`name a lock's NFT that the site knows with -lock, or "none" if there is none yet`)
	case "none":
		// The address has to be there, and has to be open. That is all there is to see.
		_, err := s.open(ctx, base+"/locks/"+noLock+".json", http.StatusNotFound, "application/json")
		return err
	}
	address := base + "/locks/" + s.lock + ".json"
	body, err := s.open(ctx, address, http.StatusOK, "application/json")
	if err != nil {
		return err
	}
	picture, err := s.pictureIn(address, body, "")
	if err != nil {
		return err
	}
	_, err = s.picture(ctx, picture)
	return err
}

// isOurs compares what the site serves with the file it should be.
func (s site) isOurs(address string, body []byte) error {
	want, err := os.ReadFile(filepath.Join(s.files, path.Base(address)))
	if err != nil {
		return err
	}
	if !bytes.Equal(want, body) {
		return fmt.Errorf("%s isn't the file in %s: the site is older or newer", address, s.files)
	}
	return nil
}

// open reads an address as a wallet does, from another site. Both ways of asking must work.
func (s site) open(ctx context.Context, address string, status int, kinds ...string) ([]byte, error) {
	var body []byte
	for _, method := range []string{http.MethodHead, http.MethodGet} {
		answer, got, err := s.ask(ctx, method, address, nil)
		if err != nil {
			return nil, err
		}
		kind, _, _ := mime.ParseMediaType(answer.Header.Get("Content-Type"))
		switch open := answer.Header.Get("Access-Control-Allow-Origin"); {
		case answer.StatusCode != status:
			return nil, fmt.Errorf("%s answers %d to %s, not %d", address, answer.StatusCode, method, status)
		case !strings.Contains(strings.Join(kinds, " ")+" ", kind+" ") || kind == "":
			return nil, fmt.Errorf("%s is %q, not %v", address, kind, kinds)
		case open != "*":
			return nil, fmt.Errorf("%s can't be read from other sites: Access-Control-Allow-Origin is %q", address, open)
		}
		body = got
	}
	return body, nil
}

func (s site) ask(ctx context.Context, method, address string, body io.Reader) (*http.Response, []byte, error) {
	r, err := http.NewRequestWithContext(ctx, method, address, body)
	if err != nil {
		return nil, nil, err
	}
	r.Header.Set("Origin", "https://example.com")
	if body != nil {
		r.Header.Set("Content-Type", "application/json")
	}
	client := *s.client
	// Not every tracker follows a redirect.
	client.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	answer, err := client.Do(r)
	if err != nil {
		return nil, nil, err
	}
	defer answer.Body.Close()
	got, err := io.ReadAll(io.LimitReader(answer.Body, 20<<20))
	return answer, got, err
}

// serves checks that the live site is for this program: what its pages say, and a transaction
// that its server makes. That one works while the program is paused, and is thrown away.
func (s site) serves(ctx context.Context, owner solana.PublicKey) error {
	base, err := url.Parse(s.project.ramURI)
	if err != nil {
		return err
	}
	pages := base.JoinPath("..", "llms.txt").String()
	answer, body, err := s.ask(ctx, http.MethodGet, pages, nil)
	if err != nil {
		return err
	}
	for _, key := range []solana.PublicKey{s.project.program, s.project.ramMint} {
		if answer.StatusCode != http.StatusOK || !bytes.Contains(body, []byte(key.String())) {
			return fmt.Errorf("%s doesn't name %s", pages, key)
		}
	}
	server := base.JoinPath("..", "api", "withdraw").String()
	question := fmt.Sprintf(`{"owner":%q,"agent":%q}`, owner, owner)
	_, body, err = s.ask(ctx, http.MethodPost, server, strings.NewReader(question))
	if err != nil {
		return err
	}
	var made struct{ Transaction string }
	if err := json.Unmarshal(body, &made); err != nil || made.Transaction == "" {
		return fmt.Errorf("%s made no transaction", server)
	}
	tx, err := solana.TransactionFromBase64(made.Transaction)
	if err != nil {
		return fmt.Errorf("%s: %w", server, err)
	}
	for _, key := range []solana.PublicKey{s.project.program, s.project.ramMint} {
		if has, err := tx.HasAccount(key); err != nil || !has {
			return fmt.Errorf("the site's server isn't on this program: its transactions don't name %s", key)
		}
	}
	return nil
}
