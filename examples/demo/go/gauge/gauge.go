// Package gauge is apart from app because the generated types import it: a
// package they import can't import them.
package gauge

import (
	"context"
	"sync"
)

// Gauge has a lock in it, so it's always used through a pointer.
type Gauge struct {
	mu        sync.Mutex
	now, most int
}

func New(ctx context.Context) (*Gauge, error) { return &Gauge{}, nil }

func Start(ctx context.Context, gauge *Gauge) error {
	gauge.mu.Lock()
	defer gauge.mu.Unlock()
	gauge.now++
	gauge.most = max(gauge.most, gauge.now)
	return nil
}

func Stop(ctx context.Context, gauge *Gauge) error {
	gauge.mu.Lock()
	defer gauge.mu.Unlock()
	gauge.now--
	return nil
}

func Most(ctx context.Context, gauge *Gauge) (int, error) {
	gauge.mu.Lock()
	defer gauge.mu.Unlock()
	return gauge.most, nil
}
