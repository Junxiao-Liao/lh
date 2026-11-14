;; lh extension prelude. Prepended to every extension entry at compile time.
;; It speaks the host protocol over the standard ports, accumulates registrations
;; (handlers stay local closures; only their data crosses to the host), wraps the
;; declared host effects, and dispatches events to the registered handlers.

(import (scheme base) (scheme cxr) (scheme read) (scheme write))

(define *lh:registrations* '())
(define *lh:tools* '())
(define *lh:commands* '())
(define *lh:hooks* '())
(define *lh:readers* '())

(define (lh:send value)
  (write value)
  (newline))

(define (lh:receive)
  (read))

(define (lh:request primitive arguments)
  (lh:send (list 'request primitive arguments))
  (let ((response (lh:receive)))
    (if (and (pair? response) (eq? (car response) 'response))
        (if (eq? (cadr response) 'ok)
            (caddr response)
            (error (caddr response)))
        (error "malformed host response"))))

(define (exec command)
  (lh:request 'exec (list command)))

(define (read-file path)
  (lh:request 'read-file (list path)))

(define (write-file path content)
  (lh:request 'write-file (list path content)))

(define (log message)
  (lh:request 'log (list message)))

(define (time)
  (lh:request 'time '()))

(define (register-tool name description schema handler)
  (set! *lh:tools* (cons (list name description schema handler) *lh:tools*))
  (set! *lh:registrations*
        (cons (list 'tool name description schema) *lh:registrations*)))

(define (register-command name description handler)
  (set! *lh:commands* (cons (list name description handler) *lh:commands*))
  (set! *lh:registrations*
        (cons (list 'command name description) *lh:registrations*)))

(define (register-hook hook handler)
  (set! *lh:hooks* (cons (list hook handler) *lh:hooks*))
  (set! *lh:registrations* (cons (list 'hook hook) *lh:registrations*)))

(define (register-catalog-reader name handler)
  (set! *lh:readers* (cons (list name handler) *lh:readers*))
  (set! *lh:registrations* (cons (list 'catalog-reader name) *lh:registrations*)))

(define (lh:do-register)
  (for-each
   (lambda (registration)
     (lh:request 'register registration))
   (reverse *lh:registrations*))
  (lh:send (list 'result 'registered)))

(define (lh:apply-handler handler argument)
  (guard (exn
          (else
           (list 'error
                 (if (error-object? exn)
                     (error-object-message exn)
                     "extension handler failed"))))
    (handler argument)))

(define (lh:do-tool payload)
  (let* ((name (cadr (assoc 'tool-name payload)))
         (arguments (cadr (assoc 'arguments payload)))
         (entry (assoc name *lh:tools*)))
    (if entry
        (lh:send (list 'result (lh:apply-handler (cadddr entry) arguments)))
        (lh:send (list 'result (list 'error "unknown extension tool"))))))

(define (lh:do-command payload)
  (let* ((name (cadr (assoc 'name payload)))
         (arguments (cadr (assoc 'arguments payload)))
         (entry (assoc name *lh:commands*)))
    (if entry
        (lh:send (list 'result (lh:apply-handler (caddr entry) arguments)))
        (lh:send (list 'result (list 'error "unknown extension command"))))))

(define (lh:do-reader payload)
  (let* ((name (cadr (assoc 'name payload)))
         (body (cadr (assoc 'body payload)))
         (entry (assoc name *lh:readers*)))
    (if entry
        (lh:send (list 'result (lh:apply-handler (caddr entry) body)))
        (lh:send (list 'result (list 'error "unknown catalog reader"))))))

(define (lh:do-hook hook payload)
  (let ((entry (assoc hook *lh:hooks*)))
    (if entry
        (lh:send (list 'result (lh:apply-handler (cadr entry) payload)))
        (lh:send (list 'result '())))))

(define (lh:handle message)
  (let ((type (cadr message))
        (payload (caddr message)))
    (cond
     ((eq? type 'register) (lh:do-register))
     ((eq? type 'tool-call) (lh:do-tool payload))
     ((eq? type 'command) (lh:do-command payload))
     ((eq? type 'read-catalog) (lh:do-reader payload))
     (else (lh:do-hook type payload)))))

(define (lh:run)
  (let loop ()
    (let ((message (lh:receive)))
      (if (eof-object? message)
          'done
          (begin
            (guard (exn
                    (else
                     (lh:send (list 'result
                                    (list 'error
                                          (if (error-object? exn)
                                              (error-object-message exn)
                                              "extension dispatch failed"))))))
              (lh:handle message))
            (loop))))))