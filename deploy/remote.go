package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"time"

	"github.com/gagliardetto/solana-go"
)

// verifyServer is OtterSec's, whose answer Solscan and Solana Explorer show.
const verifyServer = "https://verify.osec.io"

var errStillBuilding = errors.New("the server is still building. Run the same command later")

// remote asks a server to build the program from the public record, and to compare it with the
// chain.
type remote struct {
	client *http.Client
	base   string
	// poll is the wait between two looks at the job, and limit when to stop looking. The job goes on.
	poll, limit time.Duration
	out         io.Writer
}

// verify succeeds once the server says that its own build of the program has this hash.
func (r remote) verify(ctx context.Context, program, signer solana.PublicKey, hash string) error {
	question, err := json.Marshal(map[string]string{
		"program_id": program.String(), "signer": signer.String(), "repository": "", "commit_hash": "",
	})
	if err != nil {
		return err
	}
	var job struct {
		ID string `json:"request_id"`
	}
	status, err := r.ask(ctx, http.MethodPost, "/verify-with-signer", question, &job)
	if err != nil {
		return err
	}
	// 409 is a build that is running already. Its job isn't named, so only the result shows it.
	running := status == http.StatusConflict
	if !running && (status != http.StatusOK || job.ID == "") {
		return fmt.Errorf("the verification server answers %d", status)
	}
	if !running {
		fmt.Fprintf(r.out, "  the job is %s/job/%s\n", r.base, job.ID)
	}
	var end time.Time
	if r.limit > 0 {
		end = time.Now().Add(r.limit)
	}
	for {
		state := "in_progress"
		if !running {
			var now struct{ Status string }
			// One bad answer doesn't end a job that takes minutes.
			if status, err := r.ask(ctx, http.MethodGet, "/job/"+job.ID, nil, &now); err == nil && status == http.StatusOK {
				state = now.Status
			}
		}
		switch state {
		case "completed":
			return r.verified(ctx, program, hash)
		case "in_progress":
			if running && r.verified(ctx, program, hash) == nil {
				return nil
			}
		default:
			return fmt.Errorf("the job is %q. Its log: %s/logs/%s", state, r.base, job.ID)
		}
		if !end.IsZero() && time.Now().After(end) {
			return errStillBuilding
		}
		if err := sleep(ctx, r.poll); err != nil {
			return err
		}
	}
}

// verified reads what everyone sees.
func (r remote) verified(ctx context.Context, program solana.PublicKey, hash string) error {
	var now struct {
		Verified bool   `json:"is_verified"`
		Chain    string `json:"on_chain_hash"`
		Built    string `json:"executable_hash"`
	}
	path := "/status/" + program.String()
	status, err := r.ask(ctx, http.MethodGet, path, nil, &now)
	if err != nil {
		return err
	}
	if status != http.StatusOK || !now.Verified || now.Chain != hash || now.Built != hash {
		return fmt.Errorf("%s%s: verified %t, on chain %s, built %s, and our hash is %s", r.base, path, now.Verified, now.Chain, now.Built, hash)
	}
	fmt.Fprintf(r.out, "  verified: %s%s\n", r.base, path)
	return nil
}

func (r remote) ask(ctx context.Context, method, path string, body []byte, into any) (int, error) {
	question, err := http.NewRequestWithContext(ctx, method, r.base+path, bytes.NewReader(body))
	if err != nil {
		return 0, err
	}
	if body != nil {
		question.Header.Set("Content-Type", "application/json")
	}
	answer, err := r.client.Do(question)
	if err != nil {
		return 0, err
	}
	defer answer.Body.Close()
	text, err := io.ReadAll(io.LimitReader(answer.Body, 1<<20))
	if err != nil || answer.StatusCode != http.StatusOK {
		return answer.StatusCode, err
	}
	return answer.StatusCode, json.Unmarshal(text, into)
}
