package socket

// Gera um vetor do handshake Noise do WhatsApp com o código do whatsmeow.
// O lado do cliente repete handshake.go (doHandshake); o lado do servidor usa
// as mesmas primitivas de NoiseHandshake na ordem inversa.

import (
	"bytes"
	"encoding/hex"
	"fmt"
	"os"
	"testing"

	"golang.org/x/crypto/curve25519"

	"go.mau.fi/whatsmeow/util/gcmutil"
)

func key(seed byte) (priv, pub [32]byte) {
	for i := range priv {
		priv[i] = seed + byte(i)
	}
	p, _ := curve25519.X25519(priv[:], curve25519.Basepoint)
	copy(pub[:], p)
	return
}

func TestFerruxVector(t *testing.T) {
	csPriv, csPub := key(0x10)
	cePriv, cePub := key(0x30)
	ssPriv, ssPub := key(0x50)
	sePriv, sePub := key(0x70)
	header := WAConnHeader
	// Cadeia de whatsmeow_cert_chain.tsv: a folha certifica a mesma chave estática (semente 0x50).
	cert, err := hex.DecodeString(os.Getenv("FERRUX_CERT"))
	if err != nil || len(cert) == 0 {
		t.Fatal("defina FERRUX_CERT com o hex de cert_chain")
	}
	payload := []byte("client payload sintetico")

	c := NewNoiseHandshake()
	c.Start(NoiseStartPattern, header)
	c.Authenticate(cePub[:])

	s := NewNoiseHandshake()
	s.Start(NoiseStartPattern, header)
	s.Authenticate(cePub[:])
	s.Authenticate(sePub[:])
	must(t, s.MixSharedSecretIntoKey(sePriv, cePub))
	encStatic := s.Encrypt(ssPub[:])
	must(t, s.MixSharedSecretIntoKey(ssPriv, cePub))
	encCert := s.Encrypt(cert)

	c.Authenticate(sePub[:])
	must(t, c.MixSharedSecretIntoKey(cePriv, sePub))
	gotStatic, err := c.Decrypt(encStatic)
	must(t, err)
	must(t, c.MixSharedSecretIntoKey(cePriv, [32]byte(gotStatic)))
	gotCert, err := c.Decrypt(encCert)
	must(t, err)
	if !bytes.Equal(gotCert, cert) {
		t.Fatal("cert")
	}
	encPub := c.Encrypt(csPub[:])
	must(t, c.MixSharedSecretIntoKey(csPriv, sePub))
	encPayload := c.Encrypt(payload)

	sPub, err := s.Decrypt(encPub)
	must(t, err)
	must(t, s.MixSharedSecretIntoKey(sePriv, [32]byte(sPub)))
	gotPayload, err := s.Decrypt(encPayload)
	must(t, err)
	if !bytes.Equal(gotPayload, payload) {
		t.Fatal("payload")
	}

	cw, cr, err := c.extractAndExpand(c.salt, nil)
	must(t, err)
	sw, _, err := s.extractAndExpand(s.salt, nil)
	must(t, err)
	if !bytes.Equal(cw, sw) {
		t.Fatal("as chaves derivadas deveriam coincidir")
	}
	cWrite, _ := gcmutil.Prepare(cw)
	cRead, _ := gcmutil.Prepare(cr)
	out := func(k string, v []byte) { fmt.Printf("%s\t%s\n", k, hex.EncodeToString(v)) }
	out("prologue", header)
	out("client_static", csPriv[:])
	out("client_ephemeral", cePriv[:])
	out("server_static_public", ssPub[:])
	out("server_ephemeral_public", sePub[:])
	out("server_hello_static", encStatic)
	out("server_hello_payload", encCert)
	out("cert", cert)
	out("client_payload", payload)
	out("client_finish_static", encPub)
	out("client_finish_payload", encPayload)
	for i := uint32(0); i < 2; i++ {
		pt := []byte(fmt.Sprintf("quadro do cliente %d", i))
		out("client_frame_plain", pt)
		out("client_frame_cipher", cWrite.Seal(nil, generateIV(i), pt, nil))
	}
	// Quadro do servidor: o servidor escreve com a chave de leitura do cliente.
	sRead, _ := gcmutil.Prepare(cr)
	pt := []byte("quadro do servidor 0")
	ct := sRead.Seal(nil, generateIV(0), pt, nil)
	if back, err := cRead.Open(nil, generateIV(0), ct, nil); err != nil || !bytes.Equal(back, pt) {
		t.Fatal("transporte")
	}
	out("server_frame_plain", pt)
	out("server_frame_cipher", ct)
}

func must(t *testing.T, err error) {
	if err != nil {
		t.Fatal(err)
	}
}
