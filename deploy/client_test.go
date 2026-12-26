package main

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/gagliardetto/solana-go/rpc"
)

const testKey = "0a1b2c3d-secret-4e5f"

// answering serves the given statuses in turn, then a slot for ever.
func answering(t *testing.T, header http.Header, statuses ...int) (string, *atomic.Int32) {
	t.Helper()
	var calls atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		n := int(calls.Add(1))
		if n <= len(statuses) {
			for k, v := range header {
				w.Header()[k] = v
			}
			http.Error(w, "no: "+r.URL.String(), statuses[n-1])
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"jsonrpc":"2.0","id":0,"result":42}`))
	}))
	t.Cleanup(server.Close)
	return server.URL + "/?api-key=" + testKey, &calls
}

// quick is a pace that tests can wait for.
var quick = pace{gap: time.Millisecond, wait: 2 * time.Millisecond, tries: 5}

func slot(c *rpc.Client) error {
	_, err := c.GetSlot(context.Background(), rpc.CommitmentConfirmed)
	return err
}

func TestItWaitsWhenAskedToSlowDown(t *testing.T) {
	endpoint, calls := answering(t, nil, 429, 429, 429)
	client, _ := newClient(endpoint, quick)
	began := time.Now()
	if err := slot(client); err != nil {
		t.Fatal(err)
	}
	if calls.Load() != 4 {
		t.Errorf("%d calls", calls.Load())
	}
	// 2, 4 and 8 ms.
	if took := time.Since(began); took < 14*time.Millisecond {
		t.Errorf("waited only %s", took)
	}
}

func TestItWaitsAsLongAsTheServerSays(t *testing.T) {
	endpoint, _ := answering(t, http.Header{"Retry-After": {"1"}}, 429)
	client, _ := newClient(endpoint, quick)
	began := time.Now()
	if err := slot(client); err != nil {
		t.Fatal(err)
	}
	if took := time.Since(began); took < time.Second {
		t.Errorf("waited only %s", took)
	}
}

func TestItGivesUpWhenAlwaysAskedToSlowDown(t *testing.T) {
	endpoint, calls := answering(t, nil, 429, 429, 429, 429, 429, 429, 429)
	client, _ := newClient(endpoint, quick)
	if err := slot(client); err == nil {
		t.Fatal("no error")
	}
	if calls.Load() != int32(quick.tries) {
		t.Errorf("%d calls", calls.Load())
	}
}

// Going on after a 403 is how an address gets blocked for good.
func TestARefusalStopsEverything(t *testing.T) {
	for _, status := range []int{401, 403} {
		endpoint, calls := answering(t, nil, status)
		client, _ := newClient(endpoint, quick)
		for range 3 {
			if err := slot(client); !errors.Is(err, errRefused) {
				t.Fatalf("%d gave %v", status, err)
			}
		}
		if calls.Load() != 1 {
			t.Errorf("%d: %d calls", status, calls.Load())
		}
	}
}

func TestRequestsAreSpreadOut(t *testing.T) {
	endpoint, _ := answering(t, nil)
	client, _ := newClient(endpoint, pace{gap: 20 * time.Millisecond, wait: time.Millisecond, tries: 1})
	began := time.Now()
	done := make(chan error)
	for range 5 {
		go func() { done <- slot(client) }()
	}
	for range 5 {
		if err := <-done; err != nil {
			t.Fatal(err)
		}
	}
	if took := time.Since(began); took < 80*time.Millisecond {
		t.Errorf("5 requests in %s", took)
	}
}

func TestErrorsDoNotHoldTheKey(t *testing.T) {
	shown, _ := answering(t, nil, 500, 400, 403, 404)
	endpoints := []string{shown, "http://127.0.0.1:1/?api-key=" + testKey, "http://no-such-host.invalid/" + testKey}
	for _, endpoint := range endpoints {
		client, _ := newClient(endpoint, quick)
		for range 4 {
			err := slot(client)
			if err == nil {
				t.Fatal("no error")
			}
			for e := err; e != nil; e = errors.Unwrap(e) {
				if strings.Contains(e.Error(), testKey) {
					t.Errorf("leaks: %v", e)
				}
			}
		}
	}
}

// A redirect would send the key's owner's requests, and the address, to someone else.
func TestItFollowsNoRedirect(t *testing.T) {
	other, calls := answering(t, nil)
	server := httptest.NewServer(http.RedirectHandler(other, http.StatusTemporaryRedirect))
	defer server.Close()
	client, _ := newClient(server.URL, quick)
	if err := slot(client); err == nil {
		t.Error("no error")
	}
	if calls.Load() != 0 {
		t.Error("followed it")
	}
}
