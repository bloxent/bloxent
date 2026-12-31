<?php

namespace Paymenter\Extensions\Others\__NAME__\Models;

use Illuminate\Database\Eloquent\Model;

class Note extends Model
{
    protected $table = 'ext___TABLE___notes';

    protected $fillable = ['user_id', 'text'];
}
